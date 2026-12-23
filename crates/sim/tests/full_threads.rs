//! The full-stack world with a kernel thread a group in each server
//! (spec/SHELL.md 2.15, slice 1b's step HT3): `base` and `solo` seeds
//! green under the Rust driver, a seed the same run twice and in a world
//! that ran the other setting before, the hand-offs the stand-in clients
//! can reach reached, and seed 1's lines pinned.

use sim::exec::{Exec, Outcome};
use sim::full::{FullConfig, FullWorld};
use sim::full_client::{run_full_seed, Driver};
use sim::full_threads::Setting;

fn world(cfg: FullConfig, setting: Setting) -> (Exec<FullWorld>, Driver) {
    let mut e = Exec::new(FullWorld::new(cfg));
    e.world_mut().set_threads(setting);
    (e, Driver::new(cfg))
}

/// Each form of kind 23 seeds `1..=to` of `cfg` step, with readers or not.
fn hands(cfg: FullConfig, to: u64, readers: bool) -> [u64; 13] {
    let (mut e, mut d) = world(cfg, Setting::Group);
    if readers {
        e.world_mut().set_ring_cap(1);
        d.set_readers(true);
    }
    let mut sum = [0; 13];
    for seed in 1..=to {
        let _ = run_full_seed(&mut e, &mut d, seed);
        let c = &e.world().counters;
        for (s, n) in sum.iter_mut().zip(c.hands) {
            *s += n;
        }
        assert!(d.steps.done > 0 || cfg.name == "solo", "{} seed {seed}: no write done", cfg.name);
    }
    sum
}

/// The setting is read at a seed's start: a world that ran `group` gives
/// `one`'s trace after it, and the other way round, each the same as a
/// fresh world's; and the two are different runs.
#[test]
fn each_setting_gives_its_own_trace_whatever_ran_before() {
    let fresh = |setting| -> Outcome {
        let (mut e, mut d) = world(FullConfig::BASE, setting);
        run_full_seed(&mut e, &mut d, 5)
    };
    let (one, group) = (fresh(Setting::One), fresh(Setting::Group));
    assert_ne!(one.hash, group.hash, "the two settings are different runs of a seed");
    let (mut e, mut d) = world(FullConfig::BASE, Setting::Group);
    for (setting, want) in [(Setting::Group, group), (Setting::One, one), (Setting::Group, group)] {
        e.world_mut().set_threads(setting);
        assert_eq!(run_full_seed(&mut e, &mut d, 5), want, "{}", setting.name());
    }
}

/// Seed 1's lines under `group`, as `the_first_seeds_keep_their_recorded_lines`
/// pins `one`'s: only a pin sees a change in Rust that moves the trace.
/// Made again when a take began to hold one notice a row (spec/SURFACE.md
/// 5.15): each hash moved, with each seed's events and counters as they
/// were.
#[test]
fn the_first_seeds_keep_their_recorded_lines_a_thread_a_group() {
    let want = [
        (FullConfig::BASE, false, "base 1 20193 f2194775e33dc61b heal 19 crashes 8 cuts 8 lost 663 gains 20"),
        (FullConfig::SOLO, false, "solo 1 1959 ccaf5852029464d3 heal 27 crashes 9 cuts 0 lost 73 gains 12"),
        (FullConfig::BASE, true, "base 1 18829 171bee3c98d2f7ac heal 16 crashes 6 cuts 11 lost 781 gains 21"),
    ];
    for (cfg, readers, line) in want {
        let (mut e, mut d) = world(cfg, Setting::Group);
        if readers {
            e.world_mut().set_ring_cap(1);
            d.set_readers(true);
        }
        let o = run_full_seed(&mut e, &mut d, 1);
        let c = e.world().counters;
        let got = format!(
            "{} 1 {} {:016x} heal {} crashes {} cuts {} lost {} gains {}",
            cfg.name, o.events, o.hash, c.heal, c.crashes, c.cuts, c.lost, c.gains
        );
        assert_eq!(got, line, "readers {readers}");
    }
}

/// Seeds 1 to 30 of `base` step the forms these clients reach: who leads a
/// group told to its resource's other thread, an open's form 10 on each group's thread and form 4
/// after it, a form 5 for each kind 10, form 8 for a call's link gone, form
/// 9 for the scripted reuse, and a gather for each take. No client here
/// leases a session or asks a fresh point, so no lapse's form is stepped,
/// nor 6, nor 11: `world/run.ts`'s clients reach those.
#[test]
fn base_seeds_reach_the_hand_offs() {
    let h = hands(FullConfig::BASE, 30, false);
    for form in [1, 4, 5, 8, 9, 10, 12] {
        assert!(h[form] > 0, "no form {form} stepped: {h:?}");
    }
    assert_eq!([h[2], h[3], h[6], h[7], h[11]], [0; 5], "{h:?}");
}

/// Local readers fed below their ring, a feed a thread, and `solo`'s one
/// server.
#[test]
fn readers_and_solo_run_green() {
    let _ = hands(FullConfig::BASE, 10, true);
    let _ = hands(FullConfig::SOLO, 30, false);
}
