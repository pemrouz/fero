//! The root several servers share (spec/DISK.md 5.1), under the Rust driver.
//! `shared-root` is green under both thread settings and reaches each case.
//! Each plant is red on the seed named, by the monitor named. `root-gone` ends
//! on every seed with what was deleted alone unsettled: a table whose folder
//! went, or, where `data/` went whole and each table is founded anew, the
//! driver's own clients. No other monitor is red. One test, so one rule is off
//! at a time in this process.

use core::panic::AssertUnwindSafe;
use sim::exec::Exec;
use sim::full::{FullConfig, FullWorld, Setting};
use sim::full_client::{run_full_seed, Driver};
use sim::full_root::{Dials, Reach};
use std::panic::catch_unwind;

/// No plant of the world's own.
const NONE: Dials = Dials { mark_first: false, untold: false, late_mark: false, unasked: false, older: false };

/// Each plant: the rule off, or the dial; the first seed it turns red so
/// under `group`, or the one `one`'s; and the start of the red text, with a
/// piece of it.
const PLANTS: [(Option<&str>, Dials, u64, &str, &str); 15] = [
    // Clause (2): a group read before its hold is made.
    (Some("dir-lease.2"), NONE, 3, "monitor: root:", "reads None"),
    // Clause (8): a group given with its asks under way.
    (Some("dir-lease.7/give"), NONE, 4, "monitor: root:", "answers an ask `unknown` as it gives"),
    // Two holders each go on: `raft` reads the slip, or clause (1).
    (Some("dir-lease.8"), NONE, 1, "monitor: raft:", "applied a different entry"),
    (Some("dir-lease.8"), NONE, 8, "monitor: root:", "beaten at hold"),
    // Clause (7): lines read under a hold that fell are given.
    (Some("dir-lease.8/follow"), NONE, 11, "monitor: root:", "was given as it followed"),
    // Clause (5): a beaten holder at rest that looks at nothing.
    (Some("dir-lease.8/rest"), NONE, 26, "monitor: finish:", "of orders is Held"),
    // Clause (2): no second list, so two hold one group.
    (Some("dir-lease.13"), NONE, 11, "monitor: root:", "reads None"),
    // Clause (5): a crash of the computer loses the `start`, and the root's
    // note of the table refuses it.
    (Some("dir-lease.16"), NONE, 6, "monitor: finish:", "group 0 of orders is Broken"),
    // Clause (4): lines a start queued before its new `start` was written
    // count as the new hold's.
    (Some("dir-lease.16/place"), NONE, 180, "monitor: root:", "was queued under an older hold"),
    // Clause (4): a line past its range counts.
    (Some("dir-lease.17"), NONE, 1, "monitor: root:", "a row counted"),
    // Two holders again.
    (None, Dials { mark_first: true, ..NONE }, 10, "monitor: raft:", "applied a different entry"),
    (None, Dials { mark_first: true, ..NONE }, 18, "monitor: root:", "beaten at hold"),
    // Under `one`, which follows nothing: a take that waits says for whom.
    (None, Dials { untold: true, ..NONE }, 1, "monitor: finish:", "not settled"),
    // Clause (6): lines between a save's rows and its mark are read by none.
    (None, Dials { late_mark: true, ..NONE }, 36, "monitor: root:", "the lines past the mark hold"),
    // Clause (8): nobody asks a live holder for a group.
    (None, Dials { unasked: true, ..NONE }, 1, "monitor: finish:", "server 0 holds 4 groups, and server 1 holds 0"),
];

/// A copy begun anew in a deleted folder's place, `root-gone` under `group`
/// with a root's note of its tables not read (2.9): two logs under one id.
const ANEW: (&str, u64, &str, &str) = ("disk-incarnation.2/note", 585, "monitor: raft:", "applied a different entry");

/// A seed run whole in a fresh world: its red text, if any; what it reached
/// goes into `reach`.
fn run(
    cfg: FullConfig,
    setting: Setting,
    seed: u64,
    plant: Option<&'static str>,
    dials: Dials,
    reach: &mut Reach,
) -> Option<String> {
    let (mut e, mut d) = (Exec::new(FullWorld::new(cfg)), Driver::new(cfg));
    e.world_mut().set_threads(setting);
    e.world_mut().set_plant(plant);
    e.world_mut().set_root_dials(dials);
    let r = catch_unwind(AssertUnwindSafe(|| run_full_seed(&mut e, &mut d, seed)));
    for (what, n) in e.world().reach() {
        *reach.entry(what).or_default() += n;
    }
    r.err().map(|p| {
        let text = p.downcast_ref::<String>().cloned();
        text.or_else(|| p.downcast_ref::<&str>().map(|s| (*s).to_owned())).unwrap_or_default()
    })
}

#[test]
fn a_shared_root_is_green_and_each_plant_is_red_by_name() {
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let (mut wrong, mut reach, mut gone) = (Vec::new(), Reach::new(), Reach::new());
    let mut wants = |what: String, got: Option<String>, text: Option<(&str, &str)>| {
        let ok = match (&got, text) {
            (None, None) => true,
            (Some(got), Some((starts, piece))) => got.starts_with(starts) && got.contains(piece),
            _ => false,
        };
        if !ok {
            wrong.push(format!("{what}: {got:?}"));
        }
    };
    for setting in [Setting::Group, Setting::One] {
        for seed in 1..=40 {
            let got = run(FullConfig::SHARED_ROOT, setting, seed, None, NONE, &mut reach);
            wants(format!("{} seed {seed}", setting.name()), got, None);
        }
        for seed in 1..=10 {
            let got = run(FullConfig::ROOT_GONE, setting, seed, None, NONE, &mut gone);
            // `data/` whole: the servers settle, and the driver's clients do not.
            let whole = got.as_ref().is_some_and(|t| t.contains("a deleted data/"));
            let (what, unsettled) = if whole { ("data/", "ticks: client ") } else { ("folder", " is Broken") };
            let starts = format!("monitor: finish: a deleted {what} left it unsettled");
            wants(format!("root-gone {} seed {seed}", setting.name()), got, Some((&starts, unsettled)));
        }
    }
    let none = &mut Reach::new();
    // A server whose take is held up asks for no other group meanwhile (2.14).
    for seed in [331, 535] {
        let got = run(FullConfig::SHARED_ROOT, Setting::Group, seed, None, NONE, none);
        wants(format!("group seed {seed}"), got, None);
    }
    let (plant, seed, starts, piece) = ANEW;
    let got = run(FullConfig::ROOT_GONE, Setting::Group, seed, Some(plant), NONE, none);
    wants(format!("root-gone {plant} seed {seed}"), got, Some((starts, piece)));
    for (plant, dials, seed, starts, piece) in PLANTS {
        let setting = if dials.untold { Setting::One } else { Setting::Group };
        let got = run(FullConfig::SHARED_ROOT, setting, seed, plant, dials, none);
        wants(format!("{plant:?} {dials:?} seed {seed}"), got, Some((starts, piece)));
    }
    std::panic::set_hook(hook);
    assert_eq!(wrong, Vec::<String>::new());
    let cases = [
        "taken new",
        "taken killed",
        "taken let go",
        "taken hung",
        "retaken",
        "lost",
        "lost by one that woke",
        "beaten",
        "gave way",
        "lines lost",
        "late refusals",
        "loads",
        "followed",
        "followers' loads",
        "taken by a follower",
        "lines read under a hold that fell",
        "given",
        "came back",
        "saves named",
        "saves dropped",
        "saves that waited",
        "saves gone",
    ];
    for what in cases {
        assert!(reach.get(what).is_some_and(|n| *n > 0), "{what} not reached: {reach:?}");
    }
    for what in ["gone", "refused", "refounded"] {
        assert!(gone.get(what).is_some_and(|n| *n > 0), "{what} not reached: {gone:?}");
    }
}
