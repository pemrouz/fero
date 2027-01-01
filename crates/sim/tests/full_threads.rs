//! The full-stack world with a kernel thread a group in each server
//! (spec/SHELL.md 2.15): `base` and `solo` seeds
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
fn hands(cfg: FullConfig, to: u64, readers: bool) -> [u64; 26] {
    let (mut e, mut d) = world(cfg, Setting::Group);
    if readers {
        e.world_mut().set_ring_cap(1);
        d.set_readers(true);
    }
    let mut sum = [0; 26];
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
#[test]
fn the_first_seeds_keep_their_recorded_lines_a_thread_a_group() {
    let want = [
        (FullConfig::BASE, false, "base 1 16630 e7556dd977e19c1c heal 10 crashes 11 cuts 9 lost 630 gains 20"),
        (FullConfig::SOLO, false, "solo 1 1892 7e169a0bb4cbe80d heal 2 crashes 3 cuts 0 lost 17 gains 8"),
        (FullConfig::BASE, true, "base 1 18767 0199435a843b165d heal 19 crashes 7 cuts 7 lost 579 gains 19"),
    ];
    let got = want.iter().map(|&(cfg, readers, _)| {
        let (mut e, mut d) = world(cfg, Setting::Group);
        if readers {
            e.world_mut().set_ring_cap(1);
            d.set_readers(true);
        }
        let o = run_full_seed(&mut e, &mut d, 1);
        let c = e.world().counters;
        format!(
            "{} 1 {} {:016x} heal {} crashes {} cuts {} lost {} gains {}",
            cfg.name, o.events, o.hash, c.heal, c.crashes, c.cuts, c.lost, c.gains
        )
    });
    // All three at once, so a change that moves them shows each.
    assert_eq!(got.collect::<Vec<_>>(), want.map(|w| w.2));
}

/// Seeds 1 to 30 of `base` step the forms these clients reach: who leads a
/// group told to its resource's other thread, an open's form 10 on each group's thread and form 4
/// after it, a form 5 for each kind 10, form 8 for a call's link gone, form
/// 9 for the scripted reuse, and a gather for each take made ahead and a
/// form 25 for each take of one (spec/ROWSTORE.md part 2). No client here
/// leases a session or asks a fresh point, so no lapse's form is stepped,
/// nor 6, nor 11: `world/run.ts`'s clients reach those.
#[test]
fn base_seeds_reach_the_hand_offs() {
    let h = hands(FullConfig::BASE, 30, false);
    for form in [1, 4, 5, 8, 9, 10, 12, 25] {
        assert!(h[form] > 0, "no form {form} stepped: {h:?}");
    }
    assert_eq!([h[2], h[3], h[6], h[7], h[11]], [0; 5], "{h:?}");
}

/// Local readers fed below their ring, a feed a thread, and `solo`'s one
/// server. A seed ends only once its readers' feeds are read, so a life's
/// readers made just before its calm are fed.
#[test]
fn readers_and_solo_run_green() {
    let _ = hands(FullConfig::BASE, 30, true);
    let _ = hands(FullConfig::SOLO, 30, false);
}
