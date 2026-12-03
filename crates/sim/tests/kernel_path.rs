//! The kernel's path in the leader-path world, as step B1 of the kernel's
//! build leaves it (the kernel's design, 6): the world starts on it and
//! stops at the first input whose kernel function is not built yet, with a
//! panic that names the input and the step that builds it. A seed reaches
//! the kernel only through the world here: this test names no `wire` or
//! `kernel` item.
//!
//! As the steps build the inputs, the first panic moves later, and this
//! test changes with them. Every configuration's seeds stop first at the
//! stand-in's take, which step B8 builds; so no seed goes green on the
//! kernel's path before B8, whatever the order of the steps before it.

use core::panic::AssertUnwindSafe;
use std::panic::catch_unwind;

use sim::exec::Exec;
use sim::lead::{run_lead_seed, Config, LeadWorld, Plant, StreamOption};
use sim::lead_kernel::KernelPath;

fn kag() -> StreamOption {
    StreamOption::parse("kag-c0").expect("kag-c0 is an option")
}

/// The text of the panic that stops one seed of `cfg` on the kernel's path.
fn stop(cfg: Config, seed: u64) -> String {
    let run = catch_unwind(AssertUnwindSafe(|| {
        let mut exec = Exec::new(LeadWorld::<KernelPath>::new(cfg, kag()));
        run_lead_seed(&mut exec, seed)
    }));
    let err = run.expect_err("a seed on the kernel's path stops at B1");
    match (err.downcast_ref::<String>(), err.downcast_ref::<&str>()) {
        (Some(s), _) => s.clone(),
        (None, Some(s)) => (*s).to_string(),
        (None, None) => String::new(),
    }
}

#[test]
fn a_writes_only_seed_stops_at_its_first_input_not_built() {
    // The first input of a seed is the stand-in main thread's first take
    // (the page's E13): it takes from the first ticks, before any group has
    // a leader to judge, and before a first leader's gain (E8).
    let take = "kernel: Input::Take is not built yet; step B8 builds it (DESIGN 6)";
    let base = Config { writes_only: true, ..Config::BASE };
    for seed in 1..=3 {
        assert_eq!(stop(base, seed), take, "seed {seed} of base");
    }
    for name in ["lag", "tail", "cut", "links", "calls", "free"] {
        let cfg = Config { writes_only: true, ..Config::named(name).expect("a configuration") };
        assert_eq!(stop(cfg, 1), take, "seed 1 of {name}");
    }
    // With a listener on, each copy is told to listen when it is made.
    let listen = Config { writes_only: true, ..Config::LISTEN };
    assert_eq!(stop(listen, 1), "kernel: Input::Listen is not built yet; step B8 builds it (DESIGN 6)");
}

#[test]
fn the_kernels_path_runs_only_what_is_built() {
    // Only kag-c0 is built for the kernel before stage D. A world makes
    // its copies when a seed starts.
    let ka = StreamOption::parse("ka-c1").expect("ka-c1 is an option");
    let run = catch_unwind(AssertUnwindSafe(|| {
        let mut exec = Exec::new(LeadWorld::<KernelPath>::new(Config { writes_only: true, ..Config::BASE }, ka));
        run_lead_seed(&mut exec, 1)
    }));
    let err = run.expect_err("ka-c1 is not built for the kernel");
    let text = err.downcast_ref::<String>().expect("a panic's text");
    assert!(text.contains("is not built for the kernel; stage B builds kag-c0"), "{text}");
    // A plant reaches the kernel's path only from step B9.
    let base = Config { writes_only: true, ..Config::BASE };
    let run = catch_unwind(AssertUnwindSafe(|| {
        let mut w = LeadWorld::<KernelPath>::new(base, kag());
        w.set_plant(Plant::M2);
        run_lead_seed(&mut Exec::new(w), 1)
    }));
    let err = run.expect_err("a plant is not built for the kernel");
    let text = err.downcast_ref::<String>().expect("a panic's text");
    assert_eq!(text, "the kernel's path: a plant is not built yet; step B9 builds it (DESIGN 6)");
}
