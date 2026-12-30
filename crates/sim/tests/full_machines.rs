//! The full-stack world's machines as a set that changes (spec/HEAL.md
//! 5.1), under the Rust driver, on seeds 1 to 20 under both thread
//! settings: each change a seed plans reaches the world. `grow` is green,
//! with quiet copies too, and red by `voters` with `growth.1` off and by
//! `promote-now` with `learners.3` off. Node heals nothing yet (2.5), so a kill for good of
//! a placed machine leaves `heal`, `wipe` and `dirhost` red at their
//! end, by `voters` where every group kept a majority, else by `finish`
//! or `node-asks`, no other monitor red first; `wipe` by
//! `new-peer` with `raft-config.15` off.
//!
//! The soft directory's worlds, beside them: `directory` green, and red by
//! `directory` (3) with `soft-directory.1` off on every seed, with `.5` off
//! on nearly every one, and with `.3` off only where the host's table ended; `dirhost` red by (3) with
//! `.3` or `.6` off on some seed of 1 to 43.

use core::panic::AssertUnwindSafe;
use sim::exec::{Change, Exec};
use sim::full::{FullConfig, FullWorld};
use sim::full_client::{run_full_seed, Driver};
use sim::full_machines::Form;
use sim::full_threads::Setting;
use std::panic::catch_unwind;

/// A seed of `cfg` run whole in a fresh world under `setting`, with rule
/// `plant` off: the world after, and the first monitor's red text, if
/// any. The red is not printed; the tests of this file run one at a time
/// ([`each`]), so no other test's is lost.
fn run(cfg: FullConfig, setting: Setting, seed: u64, plant: Option<&'static str>) -> (Exec<FullWorld>, Option<String>) {
    run_in(cfg, setting, Form::World, seed, plant)
}

/// As [`run`], the peer ids of `form`.
fn run_in(
    cfg: FullConfig,
    setting: Setting,
    form: Form,
    seed: u64,
    plant: Option<&'static str>,
) -> (Exec<FullWorld>, Option<String>) {
    let (mut e, mut d) = (Exec::new(FullWorld::new(cfg)), Driver::new(cfg));
    e.world_mut().set_threads(setting);
    e.world_mut().machines.form = form;
    e.world_mut().set_plant(plant);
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
        grow_is_green_and_red_with_a_marker_off(setting);
        grow_with_quiet_copies_is_green(setting);
        heal_is_red_where_the_kill_takes_a_voter(setting);
        wipe_is_red_by_new_peer_at_the_first_raft_message_to_or_from_the_new_machine(setting);
        wipe_holds_new_peer_and_leaves_the_new_machine_behind(setting);
        wipe_with_io_ids_keeps_each_groups_majority(setting);
        directory_is_green_and_red_by_three_with_a_marker_off(setting);
        dirhost_is_red_by_voters_and_by_three_with_a_marker_off(setting);
    }
}

/// Whether a red text is `directory` (3)'s.
fn three(red: Option<&String>) -> bool {
    red.is_some_and(|r| r.starts_with("monitor: directory: (3) at the end "))
}

/// `directory` (spec/HEAL.md 5.1): green on seeds 1 to 20; `.1` off (no
/// announcement at an open) red by (3) on each. `.5` off (no withdrawal at
/// a close, of the life's `extra` at least) is green only where the host's
/// table ended after the last `extra` closed: no one tells the new table of
/// it. `.3` off (no announcement on a new link) is red by (3) only where a
/// crash ended the host's table, and on some seed; a seed whose servers all
/// opened again after the last take-over announces everything by `.1`, so
/// it stays green.
fn directory_is_green_and_red_by_three_with_a_marker_off(setting: Setting) {
    let (mut red3, mut red5) = (0, 0);
    for seed in 1..=20 {
        let (_, red) = run(FullConfig::DIRECTORY, setting, seed, None);
        assert_eq!(red, None, "seed {seed}");
        let (_, red) = run(FullConfig::DIRECTORY, setting, seed, Some("soft-directory.1"));
        assert!(three(red.as_ref()), "seed {seed}: {red:?}");
        let (e, red) = run(FullConfig::DIRECTORY, setting, seed, Some("soft-directory.5"));
        let ended = red.is_none() && e.world().counters.host_ends > 0;
        assert!(ended || three(red.as_ref()), "seed {seed}: {red:?}");
        red5 += u32::from(red.is_some());
        let (e, red) = run(FullConfig::DIRECTORY, setting, seed, Some("soft-directory.3"));
        assert!(red.is_none() || three(red.as_ref()), "seed {seed}: {red:?}");
        assert!(red.is_none() || e.world().counters.host_ends > 0, "seed {seed}: no table ended, and {red:?}");
        red3 += u32::from(red.is_some());
    }
    assert!(red3 > 0, "{setting:?}: soft-directory.3 off is red on no seed");
    assert!(red5 >= 18, "{setting:?}: soft-directory.5 off is red on {red5} seeds of 20");
}

/// Whether a red text is one a kill for good leaves at a seed's end while
/// Node heals nothing (spec/HEAL.md 2.5): `voters` (2) or (3), where a
/// group holds the peer killed or never grew past the machine gone; a
/// group with no leader or with copies behind (`finish`); or an ask its
/// group never answers (`node-asks`).
fn unhealed(red: &str) -> bool {
    red.starts_with("monitor: voters: at the end ")
        || red.starts_with("monitor: finish: not settled after ")
        || red.starts_with("monitor: node-asks: asks with no answer after ")
}

/// `dirhost`: red at its end on seeds 1 to 20 as a kill for good leaves
/// it ([`unhealed`]), for the machine killed, the host's at its tick, (3)
/// holding before it; with `.3` or `.6` off red by (3) on some seed of 1 to
/// 43. A server that restarts after the host's machine is killed binds at
/// its start, so `.6` off is red only where none did: under group the first
/// such seed is 43, under one 7.
fn dirhost_is_red_by_voters_and_by_three_with_a_marker_off(setting: Setting) {
    let mut reds = [0; 2];
    for seed in 1..=43 {
        if seed <= 20 {
            let (e, red) = run(FullConfig::DIRHOST, setting, seed, None);
            let red = red.unwrap_or_default();
            assert!((0..3).any(|k| e.world().machines.is_gone(k)), "seed {seed}: a machine killed for good");
            assert!(unhealed(&red), "seed {seed}: {red}");
        }
        for (k, plant) in ["soft-directory.3", "soft-directory.6"].into_iter().enumerate() {
            let (_, red) = run(FullConfig::DIRHOST, setting, seed, Some(plant));
            reds[k] += u32::from(three(red.as_ref()));
        }
    }
    assert!(reds.iter().all(|&n| n > 0), "{setting:?}: red by (3) with .3 and .6 off on {reds:?} seeds");
}

/// `grow` (spec/HEAL.md 5.1, item 1): green, with machines 1 and 2 started
/// late; `growth.1` off, no placement written, red by `voters`; and
/// `learners.3` off, a learner promoted behind the commit, red by
/// `promote-now`.
fn grow_is_green_and_red_with_a_marker_off(setting: Setting) {
    for seed in 1..=20 {
        let (e, red) = run(FullConfig::GROW, setting, seed, None);
        assert_eq!(red, None, "seed {seed}");
        assert!(e.world().life(1) >= 1 && e.world().life(2) >= 1, "seed {seed}: machines 1 and 2 started");
        let (_, red) = run(FullConfig::GROW, setting, seed, Some("growth.1"));
        assert!(red.as_ref().is_some_and(|r| r.starts_with("monitor: voters: ")), "seed {seed}: {red:?}");
        let (_, red) = run(FullConfig::GROW, setting, seed, Some("learners.3"));
        assert!(red.as_ref().is_some_and(|r| r.starts_with("monitor: promote-now: ")), "seed {seed}: {red:?}");
    }
}

/// `grow` with `quiet`'s pings (spec/HEAL.md 2.9, `Facts`): a change in
/// flight wakes a quiet leader, and a learner in the config keeps it awake,
/// so no learner is left behind a group gone quiet. Green on seeds 1 to 30;
/// with neither counted busy, seed 26 is red.
fn grow_with_quiet_copies_is_green(setting: Setting) {
    let cfg = FullConfig { ping_ms: Some(2), ..FullConfig::GROW };
    for seed in 1..=30 {
        let (e, red) = run(cfg, setting, seed, None);
        assert_eq!(red, None, "seed {seed}");
        assert!(e.world().life(2) >= 1, "seed {seed}: machine 2 started");
    }
}

/// `heal`: a seed whose kill takes a machine no group placed is green;
/// one whose kill takes a placed machine ends red as a kill for good leaves it
/// ([`unhealed`]), on most seeds.
fn heal_is_red_where_the_kill_takes_a_voter(setting: Setting) {
    let mut reds = 0;
    for seed in 1..=20 {
        let (e, red) = run(FullConfig::HEAL, setting, seed, None);
        let red = red.unwrap_or_default();
        let (victim, at) = kill(&e);
        assert!(red.is_empty() || unhealed(&red), "seed {seed}: {red}");
        reds += u32::from(!red.is_empty());
        // The heal restarted every machine down but the one killed for good.
        assert!(e.world().machines.is_gone(victim) && !e.is_up(victim), "seed {seed}: killed at tick {at}");
        assert!((0..4).all(|k| k == victim || e.is_up(k)), "seed {seed}");
    }
    assert!(reds > 10, "{setting:?}: heal red on {reds} seeds of 20");
}

/// `raft-config.15` off: a `HELLO` that names a known machine with
/// another disk id is read as the old one (spec/HEAL.md 5.1, item 1).
fn wipe_is_red_by_new_peer_at_the_first_raft_message_to_or_from_the_new_machine(setting: Setting) {
    for seed in 1..=20 {
        let (e, red) = run(FullConfig::WIPE, setting, seed, Some("raft-config.15"));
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

/// Every rule on: the wiped dir is a new peer, so `new-peer` holds, and
/// the seed ends red as a kill for good leaves it ([`unhealed`]): the new
/// machine is in no placement until healing (2.5).
fn wipe_holds_new_peer_and_leaves_the_new_machine_behind(setting: Setting) {
    for seed in 1..=20 {
        let (_, red) = run(FullConfig::WIPE, setting, seed, None);
        assert!(unhealed(&red.unwrap_or_default()), "seed {seed}");
    }
}

/// `wipe` with `io`'s peer ids, on the seeds whose kill for good takes a
/// new voter while growth runs: the group grows from one voter to three
/// in one joint change (spec/HEAL.md 2.4), so it keeps a majority and
/// answers every ask; red only at its end, by `voters` or `finish`, and
/// never by a config still joint. With
/// two promotions back to back, each seed was red by `node-asks`.
fn wipe_with_io_ids_keeps_each_groups_majority(setting: Setting) {
    let seeds: &[u64] = if setting == Setting::One { &[31, 200] } else { &[13, 69, 80, 182] };
    for &seed in seeds {
        let (_, red) = run_in(FullConfig::WIPE, setting, Form::Io, seed, None);
        let red = red.unwrap_or_default();
        let end =
            red.starts_with("monitor: voters: at the end ") || red.starts_with("monitor: finish: not settled after ");
        assert!(end && !red.contains(" is joint, "), "{setting:?} seed {seed}: {red}");
    }
}
