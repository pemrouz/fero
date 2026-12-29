//! `pace` (spec/SURFACE.md 5.1, 5.19) under the Rust driver: its seeds
//! green under each thread setting, what it is for reached, and `skip` and
//! `credit` red on their plants. `credit`'s other plant is a rule switched
//! off, so it is a row of `full_plants.rs`, whose one test switches one rule
//! at a time.

use sim::exec::Exec;
use sim::full::{Counters, FullConfig, FullWorld};
use sim::full_client::{run_full_seed, Driver, Steps};
use sim::full_threads::Setting;

/// What a run of seeds reached, summed.
#[derive(Default, Debug)]
struct Sum {
    held: u64,
    pieces: u64,
    checked: u64,
    socket: u64,
    storm: u64,
    closed: u64,
    paused: u64,
    go: u64,
    fresh: u64,
    skips: u64,
    snaps: u64,
    deltas: u64,
}

impl Sum {
    fn add(&mut self, w: &Counters, s: &Steps) {
        self.held += w.credit.held;
        self.pieces += w.credit.pieces;
        self.checked += w.credit.checked;
        self.socket += w.credit.socket;
        self.storm += w.credit.storm;
        self.closed += w.credit.closed;
        self.paused += w.hands[13];
        self.go += w.hands[14];
        self.fresh += s.fresh;
        self.skips += s.skips;
        self.snaps += s.snaps;
        self.deltas += s.deltas;
    }
}

/// Seeds `from..=to` of `pace` under `setting`, each green, in one world
/// kept and reset.
fn run(setting: Setting, from: u64, to: u64) -> Sum {
    let cfg = FullConfig::PACE;
    let mut e = Exec::new(FullWorld::new(cfg));
    e.world_mut().set_threads(setting);
    let mut d = Driver::new(cfg);
    let mut sum = Sum::default();
    for seed in from..=to {
        let _ = run_full_seed(&mut e, &mut d, seed);
        sum.add(&e.world().counters, &d.steps);
    }
    sum
}

/// Under each thread setting: frames of `flow`'s wait for credit, frames
/// wait for their reader's socket, every client's links are cut at the
/// storm, forms 13 and 14 are stepped, and fresh pictures come, each
/// checked by `skip`. A frame is cut at its messages' ends under some: a
/// thread a group frames fewer messages together.
#[test]
fn pace_seeds_are_green_and_reach_credit_sockets_the_storm_and_skips() {
    let mut pieces = 0;
    for setting in [Setting::One, Setting::Group, Setting::Shared(2)] {
        let s = run(setting, 1, 30);
        pieces += s.pieces;
        assert!(s.held > 100 && s.checked > s.held && s.socket > 100, "{setting:?}: {s:?}");
        assert!(s.storm >= 30 && s.snaps > 0 && s.deltas > 0, "{setting:?}: {s:?}");
        // Form 13 goes once a frame is held, 14 once none is; a link that
        // ends paused had no 14.
        assert!(s.paused > 0 && s.go > 0 && s.go <= s.paused, "{setting:?}: {s:?}");
        assert!(s.fresh > 0 && s.skips == s.fresh, "{setting:?}: {s:?}");
    }
    assert!(pieces > 0, "no frame cut");
}

/// The first seed of `pace` of the first `to` a plant turns red, and its
/// text.
fn first_red(to: u64, plant: impl Fn(&mut FullWorld, &mut Driver)) -> Option<(u64, String)> {
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let cfg = FullConfig::PACE;
    let mut red = None;
    for seed in 1..=to {
        let (mut e, mut d) = (Exec::new(FullWorld::new(cfg)), Driver::new(cfg));
        plant(e.world_mut(), &mut d);
        let r = std::panic::catch_unwind(core::panic::AssertUnwindSafe(|| run_full_seed(&mut e, &mut d, seed)));
        if let Err(p) = r {
            let text = p.downcast_ref::<String>().cloned().or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string()));
            red = Some((seed, text.unwrap_or_default()));
            break;
        }
    }
    std::panic::set_hook(hook);
    red
}

/// `skip`'s plant: client 0's fold of a fresh picture keeps a row's older
/// version.
#[test]
fn skip_is_red_on_a_fold_that_keeps_a_row_s_older_version() {
    let (seed, text) = first_red(30, |_, d| d.set_keeps_old(true)).expect("no seed of 30 red");
    assert!(text.starts_with("monitor: skip:") && text.contains("after a fresh picture"), "seed {seed}: {text}");
}

/// `credit`'s plant: a frame of `CREDIT`s alone goes on to a kernel
/// thread, as before the link thread stopped it.
#[test]
fn credit_is_red_on_a_frame_of_credits_alone_that_reaches_a_thread() {
    let (seed, text) = first_red(30, |w, _| w.set_credits_up(true)).expect("no seed of 30 red");
    assert!(
        text.starts_with("monitor: credit:") && text.contains("a frame of CREDITs alone reached a kernel thread"),
        "seed {seed}: {text}"
    );
}

/// `credit`'s plant: at Node's close each frame that waits goes whole, not
/// its `END`s alone. Such a close is rare: seed 33 is the first under `one`
/// that holds one, and none of 1 to 100 does under `group` or `shared2`.
#[test]
fn credit_is_red_on_a_close_that_sends_what_waits_whole() {
    let (seed, text) = first_red(33, |w, _| w.set_close_whole(true)).expect("no seed of 33 red");
    assert!(
        text.starts_with("monitor: credit:") && text.contains("at Node's close") && text.contains("not an END alone"),
        "seed {seed}: {text}"
    );
}

/// `credit`'s plant: at `out` 0 a whole frame that waits goes, not one
/// message of it.
#[test]
fn credit_is_red_on_a_whole_frame_let_go_at_out_0() {
    let (seed, text) = first_red(30, |w, _| w.set_frame_alone(true)).expect("no seed of 30 red");
    assert!(
        text.starts_with("monitor: credit:") && text.contains("with 0 out, past the window"),
        "seed {seed}: {text}"
    );
}
