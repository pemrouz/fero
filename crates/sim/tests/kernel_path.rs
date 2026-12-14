//! The kernel's path in the leader-path world, as step B8 of the kernel's
//! build leaves it (the kernel's design, 6): a writes-only seed runs whole
//! on it, the stand-in main thread's takes, reads and listens among its
//! inputs (the page's E13). A seed reaches the kernel only through the
//! world here: this test names no `wire` or `kernel` item.
//!
//! The kernel's path and the model's make the same calls on the same seed,
//! so a seed's count of events and the world's counters agree between
//! them, but for one pair in `free`: the free list is the model's alone
//! (`row-store.7` is slice 3), so there an ask whose key lost its place
//! meets the overlay on the model's path and a log end that differs on the
//! kernel's. Their trace hashes differ by design, since each path hands on
//! its rows in its own order (the kernel's design, 2.8).

use core::panic::AssertUnwindSafe;
use std::panic::catch_unwind;

use sim::exec::Exec;
use sim::lead::{run_lead_seed, Config, LeadWorld, Path, Plant, Plantable, StreamOption};
use sim::lead_kernel::KernelPath;
use sim::lead_path::ModelPath;

fn kag() -> StreamOption {
    StreamOption::parse("kag-c0").expect("kag-c0 is an option")
}

/// The table dial (`Config::call_table`; the kernel's design, 5.3). The
/// kernel builds no table of running calls in slice 1, so a world on its
/// path runs the model with the dial off, whatever the configuration says:
/// every named configuration has it on, and none can turn it on here.
#[test]
fn a_world_on_the_kernels_path_runs_with_the_table_dial_off() {
    const { assert!(!KernelPath::CALL_TABLE && ModelPath::CALL_TABLE) };
    for name in Config::ALL {
        let cfg = Config::named(name).expect("a configuration");
        assert!(cfg.call_table, "{name}: on by default");
        assert!(!LeadWorld::<KernelPath>::new(cfg, kag()).call_table(), "{name}: off on the kernel's path");
        assert!(LeadWorld::<ModelPath>::new(cfg, kag()).call_table(), "{name}: on on the model's path");
    }
}

/// One seed of `cfg` on path `P`: its count of events and the world's
/// counters, as text. In `free`, the asks that met a log end that differs
/// and those that met the overlay are left out (above).
fn seed<P: Path + Plantable>(cfg: Config, seed: u64) -> (u64, String) {
    let mut exec = Exec::new(LeadWorld::<P>::new(cfg, kag()));
    let out = run_lead_seed(&mut exec, seed);
    let mut c = exec.world().counters;
    if cfg.free_list {
        c.per_ask[..2].fill(0);
    }
    (out.events, format!("{c:?}"))
}

#[test]
fn a_writes_only_seed_runs_whole_on_the_kernels_path_as_on_the_models() {
    let base = Config { writes_only: true, ..Config::BASE };
    for s in 1..=3 {
        assert_eq!(seed::<KernelPath>(base, s), seed::<ModelPath>(base, s), "seed {s} of base");
    }
    for name in ["lag", "tail", "cut", "links", "calls", "free", "listen", "bytes"] {
        let cfg = Config { writes_only: true, ..Config::named(name).expect("a configuration") };
        assert_eq!(seed::<KernelPath>(cfg, 1), seed::<ModelPath>(cfg, 1), "seed 1 of {name}");
    }
}

#[test]
fn a_listener_takes_notices_and_the_stand_in_reads_between_takes() {
    // With a listener on, each copy is told to listen when it is made, and
    // the stand-in reads rows between takes: the counters the page's
    // `listen` minima read move on the kernel's path too.
    let cfg = Config { writes_only: true, ..Config::LISTEN };
    let mut exec = Exec::new(LeadWorld::<KernelPath>::new(cfg, kag()));
    run_lead_seed(&mut exec, 1);
    let c = exec.world().counters;
    assert!(c.notices_listened > 0, "a listener took notices: {c:?}");
    assert!(c.reads_between > 0, "the stand-in read between takes: {c:?}");
}

#[test]
fn the_kernels_path_runs_only_what_is_built() {
    // Only kag-c0 is built for the kernel, and ka-c0 runs as its control
    // (since step D3). A world makes its copies when a seed starts.
    let ka = StreamOption::parse("ka-c1").expect("ka-c1 is an option");
    let run = catch_unwind(AssertUnwindSafe(|| {
        let mut exec = Exec::new(LeadWorld::<KernelPath>::new(Config { writes_only: true, ..Config::BASE }, ka));
        run_lead_seed(&mut exec, 1)
    }));
    let err = run.expect_err("ka-c1 is not built for the kernel");
    let text = err.downcast_ref::<String>().expect("a panic's text");
    assert!(text.contains("is not built for the kernel; it builds kag-c0, and runs ka-c0 as its control"), "{text}");
}

#[test]
fn each_path_refuses_the_others_plants_by_name() {
    // Since step B9 the kernel's path takes the kernel's plants, a rule id
    // switched off (`Plant::RuleOff`), and the model's path the page's. A
    // path that ran the other's plant as no plant would pass a run that
    // planted nothing. Each refuses before any call into the kernel, so no
    // rule is switched in this test run (the kernel's design, 4.5).
    let base = Config { writes_only: true, ..Config::BASE };
    let refused = |plant: Plant, model: bool| -> String {
        let run = catch_unwind(AssertUnwindSafe(|| {
            if model {
                let mut w = LeadWorld::<ModelPath>::new(base, kag());
                w.set_plant(plant);
                run_lead_seed(&mut Exec::new(w), 1)
            } else {
                let mut w = LeadWorld::<KernelPath>::new(base, kag());
                w.set_plant(plant);
                run_lead_seed(&mut Exec::new(w), 1)
            }
        }));
        let err = run.expect_err("the other path's plant is refused");
        err.downcast_ref::<String>().expect("a panic's text").clone()
    };
    assert_eq!(
        refused(Plant::M2, false),
        "the kernel's path: the plant M2 is the model's path's; the kernel's plants switch a rule id off \
         (KERNEL_PLANTS)"
    );
    assert_eq!(
        refused(Plant::RuleOff("writer-time.3"), true),
        "the model's path: writer-time.3 is a kernel plant, a rule switched off in the kernel; it runs on --path \
         kernel only"
    );
}
