//! `short` (spec/HEAL.md 5.1) under the Rust driver: its seeds 1 to 20 are
//! green under both thread settings, and refuse at least one write
//! `disk-full` between them (`disk-full` (4)).

use sim::exec::Exec;
use sim::full::{FullConfig, FullWorld};
use sim::full_client::{run_full_seed, Driver};
use sim::full_threads::Setting;

/// `disk-full`'s code (spec/SHAPES.md 11.7), read from the page and not from
/// `wire`, which this test does not name.
const DISK_FULL: u8 = 71;

#[test]
fn short_is_green_and_refuses_writes_disk_full_while_its_disks_are_short() {
    for setting in [Setting::Group, Setting::One] {
        let (mut refused, mut spans) = (0, 0);
        for seed in 1..=20 {
            let cfg = FullConfig::SHORT;
            let (mut e, mut d) = (Exec::new(FullWorld::new(cfg)), Driver::new(cfg));
            e.world_mut().set_threads(setting);
            run_full_seed(&mut e, &mut d, seed);
            refused += e.world().refused().get(&DISK_FULL).copied().unwrap_or(0);
            spans += (0..cfg.servers).map(|k| e.world().machines.disks.spans(k).len()).sum::<usize>();
        }
        assert!(refused > 0 && spans > 0, "{setting:?}: {refused} refused disk-full over {spans} spans");
    }
}
