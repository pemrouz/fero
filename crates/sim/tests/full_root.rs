//! The root several servers share (spec/DISK.md 5.1), under the Rust driver.
//! `shared-root` is green under both thread settings once `io`'s two owed
//! answers are given, and reaches each case; without them the seeds named
//! are red. Each plant is red on the seed named, by the monitor named.
//! `root-gone` ends unsettled on every seed, and no other monitor is red
//! first. One test, so one rule is off at a time in this process.

use core::panic::AssertUnwindSafe;
use sim::exec::Exec;
use sim::full::{FullConfig, FullWorld, Setting};
use sim::full_client::{run_full_seed, Driver};
use sim::full_root::{Dials, Reach};
use std::panic::catch_unwind;

/// `io` as it is, and with what it owes given.
const AS_IS: Dials = Dials { mark_first: false, untold: false, owed: false };
const OWED: Dials = Dials { owed: true, ..AS_IS };

/// Each plant: the rule off, or the dial; the first seed it turns red under
/// `group`; and the start of the red text, with a piece of it.
const PLANTS: [(Option<&str>, Dials, u64, &str, &str); 9] = [
    // Clause (2): a table read before its hold is made.
    (Some("dir-lease.2"), AS_IS, 1, "monitor: root:", "applied in term 1, reads None"),
    // Two holders each go on: `raft` reads the slip, or clause (1).
    (Some("dir-lease.8"), AS_IS, 1, "monitor: raft:", "applied a different entry"),
    (Some("dir-lease.8"), AS_IS, 3, "monitor: root:", "beaten at hold"),
    // No second list, so two hold one table.
    (Some("dir-lease.13"), AS_IS, 32, "monitor: finish:", "holds other rows"),
    // Clause (2): a crash of the computer loses the `start`.
    (Some("dir-lease.16"), AS_IS, 6, "monitor: root:", "reads None"),
    // Lines before the place `start` names are lost to the next holder.
    (Some("dir-lease.16/place"), AS_IS, 26, "monitor: one-leader:", "two leaders in term"),
    // Clause (4): a line past its range counts.
    (Some("dir-lease.17"), AS_IS, 1, "monitor: root:", "a row counted"),
    (None, Dials { mark_first: true, ..AS_IS }, 3, "monitor: raft:", "applied a different entry"),
    (None, Dials { untold: true, ..AS_IS }, 1, "monitor: finish:", "not settled"),
];

/// Seeds red until `io` gives what it owes (5.1, *Found*): a beaten
/// holder at rest that looks at nothing, and a restore that waits for a
/// live holder with every later one of its thread behind it.
const OWES: [(Setting, u64, &str); 3] = [
    (Setting::Group, 370, "server 0's table totals is Held"),
    (Setting::One, 46, "server 2's table totals is Held"),
    (Setting::One, 40, "held by server 1, has no copy that leads"),
];

/// What a deleted folder still breaks (5.1, *Found*): a hold made in the
/// folder that came after it, above a number that is not there, so the
/// holder below it answers on; and a second log under the table's old id,
/// read by a server that keeps the rows of the first.
const GONE: [(Setting, u64, &str, &str); 2] = [
    (Setting::Group, 2029, "monitor: root:", "beaten at hold 2 of orders"),
    (Setting::One, 3965, "kernel:", "batch starts at offset 12"),
];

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
fn a_shared_root_is_green_and_each_plant_and_owed_answer_is_red_by_name() {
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
            let got = run(FullConfig::SHARED_ROOT, setting, seed, None, OWED, &mut reach);
            wants(format!("{} seed {seed}", setting.name()), got, None);
        }
        for seed in 1..=10 {
            let got = run(FullConfig::ROOT_GONE, setting, seed, None, AS_IS, &mut gone);
            wants(format!("root-gone {} seed {seed}", setting.name()), got, Some(("monitor: finish:", "not settled")));
        }
    }
    let none = &mut Reach::new();
    for (setting, seed, piece) in OWES {
        let got = run(FullConfig::SHARED_ROOT, setting, seed, None, AS_IS, none);
        wants(format!("{} seed {seed} as is", setting.name()), got, Some(("monitor: finish:", piece)));
        let got = run(FullConfig::SHARED_ROOT, setting, seed, None, OWED, none);
        wants(format!("{} seed {seed} owed", setting.name()), got, None);
    }
    for (setting, seed, starts, piece) in GONE {
        let got = run(FullConfig::ROOT_GONE, setting, seed, None, AS_IS, none);
        wants(format!("root-gone {} seed {seed}", setting.name()), got, Some((starts, piece)));
    }
    let got = run(FullConfig::ROOT_GONE, Setting::Group, 2029, None, OWED, none);
    wants(String::from("root-gone group seed 2029 owed"), got, Some(("monitor: finish:", "not settled")));
    for (plant, dials, seed, starts, piece) in PLANTS {
        let got = run(FullConfig::SHARED_ROOT, Setting::Group, seed, plant, dials, none);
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
    ];
    for what in cases {
        assert!(reach.get(what).is_some_and(|n| *n > 0), "{what} not reached: {reach:?}");
    }
    assert!(gone.get("gone").is_some_and(|n| *n > 0), "{gone:?}");
}
