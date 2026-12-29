//! Each plant `base` carries (server/DESIGN.md 4.2) is caught in the
//! full-stack world by the monitor its row names, under the Rust driver.
//! One test, so one rule is off at a time in this process.

use core::ops::RangeInclusive;
use sim::exec::Exec;
use sim::full::{FullConfig, FullWorld};
use sim::full_client::{run_full_seed, Driver};

/// The plants, each with the monitor that must catch it and a piece of
/// that monitor's text, so a row fails when another check of the same
/// monitor catches it first.
const PLANTS: [(&str, &str, &str); 9] = [
    ("slot-table.3", "node-asks", "with no answer after"),
    ("cluster-version.1", "frames", "a frame of version 0"),
    ("links.1", "frames", "two member links up to one peer"),
    ("links.2", "world", "names project"),
    ("links.3", "frames", "after a frame it must refuse"),
    ("links.5", "frames", "on a frame it must take"),
    // N1, on `base` though 4.2 names `leader`: a copy dropped, not
    // refused, is an ask open when the seed ends.
    ("route-forward.1", "node-asks", "with no answer at the end"),
    // N4: a copy forwarded again, caught by `frames`' forwarded-once
    // check (before it, by `node-asks`' deadline).
    ("client-sessions.14", "frames", "a copy it forwarded before"),
    // An opener that founds on any answer of the store: a second server
    // founds the name with its own candidate (spec/HEAL.md 2.3).
    ("genesis-conditional-create.3", "one-id", "another copy with"),
];

/// The kernel's site: a leader's answers go before their commit. A write
/// told `done` and then lost is read by `finish` at the seed's end, as on
/// seed 19, the first of 200 to show it. Its stream keeps a gap no later
/// write fills, so a seed may show the plant before that read, by the heal's
/// one check: the client's newest copy still in a Node (`node-asks`), or in
/// none and the write not settled (`finish`), as some of seeds 1 to 18 do;
/// the rest are green. Which form a seed shows is where that copy is when
/// the heal ends.
const ANSWERS_EARLY: (&str, &str, &str) = ("writer-judging.10", "finish", "a write told `done`");

/// The first seed of `seeds` of `cfg` a plant of `id` turns red, and its text.
fn first_red(cfg: FullConfig, id: &'static str, seeds: RangeInclusive<u64>, readers: bool) -> Option<(u64, String)> {
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let mut found = None;
    for seed in seeds {
        let mut e = Exec::new(FullWorld::new(cfg));
        e.world_mut().set_plant(Some(id));
        let mut d = Driver::new(cfg);
        if readers {
            e.world_mut().set_ring_cap(1);
            d.set_readers(true);
        }
        let r = std::panic::catch_unwind(core::panic::AssertUnwindSafe(|| run_full_seed(&mut e, &mut d, seed)));
        if let Err(p) = r {
            let text =
                p.downcast_ref::<String>().cloned().or_else(|| p.downcast_ref::<&str>().map(|s| (*s).to_string()));
            found = Some((seed, text.unwrap_or_default()));
            break;
        }
    }
    std::panic::set_hook(hook);
    found
}

/// A plant the reader watch catches, with local readers below a small
/// ring: each batch of the group to each subscription.
const READER_PLANTS: [(&str, &str, &str); 1] = [("subscribe.6", "flow", "skipped the batch")];

/// A plant of `pace` (spec/SURFACE.md 5.19): the link's credit switched
/// off at `io`'s site and the stand-in's, so a frame goes past the window
/// its reader granted.
const PACE_PLANTS: [(&str, &str, &str); 1] = [("subscribe.33", "credit", "past the window")];

#[test]
fn each_base_plant_is_caught_by_its_monitor() {
    let rows = PLANTS.iter().map(|r| (r, false, FullConfig::BASE, 1..=20));
    let rows = rows.chain(READER_PLANTS.iter().map(|r| (r, true, FullConfig::BASE, 1..=20)));
    let rows = rows.chain(PACE_PLANTS.iter().map(|r| (r, false, FullConfig::PACE, 1..=20)));
    for (&(id, monitor, piece), readers, cfg, seeds) in rows.chain([(&ANSWERS_EARLY, false, FullConfig::BASE, 19..=19)])
    {
        let red = first_red(cfg, id, seeds.clone(), readers);
        let (seed, text) = red.unwrap_or_else(|| panic!("{id}: no seed of {seeds:?} red"));
        assert!(
            text.starts_with(&format!("monitor: {monitor}:")) && text.contains(piece),
            "{id}: seed {seed} red by another check: {text}"
        );
    }
}
