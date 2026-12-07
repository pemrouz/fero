//! Each plant `base` carries (server/DESIGN.md 4.2) is caught in the
//! full-stack world by the monitor its row names, under the Rust driver.
//! One test, so one rule is off at a time in this process.

use sim::exec::Exec;
use sim::full::{FullConfig, FullWorld};
use sim::full_client::{run_full_seed, Driver};

/// The plants, each with the monitor that must catch it.
const PLANTS: [(&str, &str); 6] = [
    ("slot-table.3", "node-asks"),
    ("cluster-version.1", "frames"),
    ("links.1", "frames"),
    ("links.2", "world"),
    ("links.3", "frames"),
    ("links.5", "frames"),
];

/// The first seed of `cfg` a plant of `id` turns red, and its text.
fn first_red(cfg: FullConfig, id: &'static str, seeds: u64, readers: bool) -> Option<(u64, String)> {
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let mut found = None;
    for seed in 1..=seeds {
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
const READER_PLANTS: [(&str, &str); 1] = [("subscribe.6", "flow")];

#[test]
fn each_base_plant_is_caught_by_its_monitor() {
    let rows = PLANTS.iter().map(|r| (r, false)).chain(READER_PLANTS.iter().map(|r| (r, true)));
    for (&(id, monitor), readers) in rows {
        let red = first_red(FullConfig::BASE, id, 20, readers);
        let (seed, text) = red.unwrap_or_else(|| panic!("{id}: no seed of 20 red"));
        assert!(text.starts_with(&format!("monitor: {monitor}:")), "{id}: seed {seed} red by another: {text}");
    }
}
