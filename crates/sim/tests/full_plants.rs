//! Each plant `base` carries (server/DESIGN.md 4.2) is caught in the
//! full-stack world by the monitor its row names, under the Rust driver.
//! One test, so one rule is off at a time in this process.

use sim::exec::Exec;
use sim::full::{FullConfig, FullWorld};
use sim::full_client::{run_full_seed, Driver};

/// The plants, each with the monitor that must catch it and a piece of
/// that monitor's text, so a row fails when another check of the same
/// monitor catches it first.
const PLANTS: [(&str, &str, &str); 10] = [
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
    // The kernel's site: a leader's answers go before their commit. A write told `done` and then lost
    // leaves its stream a gap no later write fills: each copy after it is
    // told `gap`, and the client's write is still open at the heal's last
    // calm tick, before `finish` would read the lost write. The heal's one
    // check says so in two ways: an ask open in a Node (`node-asks`), or
    // none open and a write not ended (`finish`). It was the first while a
    // copy could wait in a relay whose leader's link had gone, and is the
    // second since such a copy ends with its link (spec/SHELL.md 5.1).
    ("writer-judging.10", "finish", "not settled after"),
    // An opener that founds on any answer of the store: a second server
    // founds the name with its own candidate (spec/HEAL.md 2.3).
    ("genesis-conditional-create.3", "one-id", "another copy with"),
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
const READER_PLANTS: [(&str, &str, &str); 1] = [("subscribe.6", "flow", "skipped the batch")];

#[test]
fn each_base_plant_is_caught_by_its_monitor() {
    let rows = PLANTS.iter().map(|r| (r, false)).chain(READER_PLANTS.iter().map(|r| (r, true)));
    for (&(id, monitor, piece), readers) in rows {
        let red = first_red(FullConfig::BASE, id, 20, readers);
        let (seed, text) = red.unwrap_or_else(|| panic!("{id}: no seed of 20 red"));
        assert!(
            text.starts_with(&format!("monitor: {monitor}:")) && text.contains(piece),
            "{id}: seed {seed} red by another check: {text}"
        );
    }
}
