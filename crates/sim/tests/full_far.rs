//! Saved rows for another computer (spec/DISK.md 5.2), under the Rust
//! driver. `far` is green under both thread settings and reaches each case,
//! and each plant is red on the seed named, by the monitor named. One test,
//! so one rule is off at a time in this process.

use core::panic::AssertUnwindSafe;
use sim::exec::Exec;
use sim::full::{FullConfig, FullWorld, Setting};
use sim::full_client::{run_full_seed, Driver};
use sim::full_root::{Dials, Reach};
use std::panic::catch_unwind;

/// Each plant: the rule off, or the world's own, a save named after later
/// rows replaced its copy; the first seed it turns red so under `group`; and
/// the start of the red text, with a piece of it.
const PLANTS: [(Option<&str>, u64, &str, &str); 3] = [
    (
        Some("raft-snapshot.7"),
        8,
        "monitor: far",
        "its commit 35, its entry there of term Some(3), is replaced by the rows at index 34",
    ),
    (
        Some("raft-snapshot.9"),
        54,
        "monitor: far",
        "its commit 30, its entry there of term Some(2), is replaced by the rows at index 31",
    ),
    (None, 1, "monitor: root", "the lines past the mark hold"),
];

/// A seed run whole in a fresh world: its red text, if any; what it reached
/// goes into `reach`.
fn run(setting: Setting, seed: u64, plant: Option<&'static str>, older: bool, reach: &mut Reach) -> Option<String> {
    let cfg = FullConfig::FAR;
    let (mut e, mut d) = (Exec::new(FullWorld::new(cfg)), Driver::new(cfg));
    e.world_mut().set_threads(setting);
    e.world_mut().set_plant(plant);
    e.world_mut().set_root_dials(Dials { older, ..Dials::default() });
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
fn far_copies_are_green_and_each_plant_is_red_by_name() {
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let (mut wrong, mut reach) = (Vec::new(), Reach::new());
    for setting in [Setting::Group, Setting::One] {
        for seed in 1..=20 {
            if let Some(got) = run(setting, seed, None, false, &mut reach) {
                wrong.push(format!("{} seed {seed}: {got}", setting.name()));
            }
        }
    }
    for (plant, seed, starts, piece) in PLANTS {
        let got = run(Setting::Group, seed, plant, plant.is_none(), &mut Reach::new());
        if !got.as_ref().is_some_and(|got| got.starts_with(starts) && got.contains(piece)) {
            wrong.push(format!("{plant:?} seed {seed}: {got:?}"));
        }
    }
    std::panic::set_hook(hook);
    assert_eq!(wrong, Vec::<String>::new());
    for what in ["files sent", "files whole", "files dropped", "copies replaced", "copies begun", "loads"] {
        assert!(reach.get(what).is_some_and(|n| *n > 0), "{what} not reached: {reach:?}");
    }
}
