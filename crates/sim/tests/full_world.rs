//! The full-stack world under the Rust driver (server/DESIGN.md 2.1):
//! `base` and `solo` seeds green, a seed the same run twice and in a world
//! used before, the chaos and the scripted frames reached, and local
//! readers below a small ring fed the log.

use sim::exec::{Exec, Outcome};
use sim::full::{Counters, FullConfig, FullWorld};
use sim::full_client::{finish, heal_more, heal_start, run_full_seed, settled, Driver, Steps};
use sim::full_monitor::Counts;
use sim::full_threads::Setting;

fn world(cfg: FullConfig) -> (Exec<FullWorld>, Driver) {
    (Exec::new(FullWorld::new(cfg)), Driver::new(cfg))
}

/// What a run of seeds reached, summed.
#[derive(Default, Debug)]
struct Sum {
    world: Counters,
    monitor: Counts,
    steps: Steps,
}

impl Sum {
    fn add(&mut self, e: &Exec<FullWorld>, d: &Driver) {
        let (w, m, s) = (e.world().counters, e.world().monitor_counts(), d.steps);
        self.world.crashes += w.crashes;
        self.world.cuts += w.cuts;
        self.world.lost += w.lost;
        self.world.gains += w.gains;
        self.world.feeds += w.feeds;
        self.world.local_batches += w.local_batches;
        self.monitor.forwards += m.forwards;
        self.monitor.refused_frames += m.refused_frames;
        self.monitor.legal_again += m.legal_again;
        self.monitor.other_project += m.other_project;
        self.monitor.answers += m.answers;
        self.monitor.pointers += m.pointers;
        self.monitor.applies += m.applies;
        self.monitor.sents += m.sents;
        self.monitor.leaders += m.leaders;
        self.monitor.turns += m.turns;
        self.steps.turns += s.turns;
        self.steps.done += s.done;
        self.steps.refused += s.refused;
        self.steps.snaps += s.snaps;
        self.steps.deltas += s.deltas;
        self.steps.scripted += s.scripted;
    }
}

/// Seeds `from..=to` of `cfg`, each green, in one world kept and reset.
fn run(cfg: FullConfig, from: u64, to: u64, readers: bool) -> Sum {
    let (mut e, mut d) = world(cfg);
    if readers {
        e.world_mut().set_ring_cap(1);
        d.set_readers(true);
    }
    let mut sum = Sum::default();
    for seed in from..=to {
        let _ = run_full_seed(&mut e, &mut d, seed);
        sum.add(&e, &d);
    }
    sum
}

#[test]
fn a_seed_gives_the_same_trace_twice_and_in_a_world_used_before() {
    let (mut e, mut d) = world(FullConfig::BASE);
    let first: Outcome = run_full_seed(&mut e, &mut d, 5);
    let (mut f, mut g) = world(FullConfig::BASE);
    assert_eq!(run_full_seed(&mut f, &mut g, 5), first, "a fresh world");
    let other = run_full_seed(&mut f, &mut g, 9);
    assert_ne!(other.hash, first.hash, "another seed, another trace");
    assert_eq!(run_full_seed(&mut f, &mut g, 5), first, "a world used before, reset in place");
    let (mut s, mut t) = world(FullConfig::SOLO);
    let solo = run_full_seed(&mut s, &mut t, 5);
    assert_eq!(run_full_seed(&mut s, &mut t, 5), solo, "solo, again");
}

/// `solo` seeds 108 and 199 (server/DESIGN.md 2.1, "No turn owed at the
/// end"): the heal restarts server 0, and its new life wakes its main
/// thread for its kind 10 item in that same tick, so at the heal's start
/// all else the world reads is settled but that turn. The heal must still
/// give it its turn: `world` fails a wake still owed at the end.
#[test]
fn a_life_the_heal_starts_gets_its_turn() {
    let cfg = FullConfig::SOLO;
    let (mut e, mut d) = world(cfg);
    for seed in [108, 199] {
        e.begin(seed, cfg.chaos);
        d.reset(seed);
        d.run_to_end(&mut e);
        assert!(e.world().node(0, 0).is_none(), "solo seed {seed}: server 0 is down at the heal");
        heal_start(&mut e, &mut d);
        d.run_to_end(&mut e);
        let why = e.world().unsettled(false);
        assert!(
            d.settled() && why.as_deref() == Some("server 0's main thread is owed a turn"),
            "solo seed {seed}: {why:?}"
        );
        let mut n = 0;
        while !settled(&e, &d) {
            n += 1;
            heal_more(&mut e, &d, n);
            d.run_to_end(&mut e);
        }
        let _ = finish(&mut e, &d);
    }
}

/// Seed 1 of `base`, of `solo` and of `base` with readers keep their
/// recorded lines, `sim-run full`'s form: `full-compare.sh` holds the WASM
/// build to the native one, both built from the same code, so only a pin
/// sees a change in Rust that moves the world's trace. Gains are the terms
/// a copy was seen leading in.
#[test]
fn the_first_seeds_keep_their_recorded_lines() {
    let want = [
        (FullConfig::BASE, false, "base 1 6010 58b79b75090e69aa heal 6 crashes 9 cuts 9 lost 371 gains 26"),
        (FullConfig::SOLO, false, "solo 1 816 39facbeeb9a68f96 heal 5 crashes 6 cuts 0 lost 40 gains 14"),
        (FullConfig::BASE, true, "base 1 6497 1fc4926b531dc591 heal 6 crashes 9 cuts 9 lost 371 gains 26"),
    ];
    let got = want.iter().map(|&(cfg, readers, _)| {
        let (mut e, mut d) = world(cfg);
        if readers {
            e.world_mut().set_ring_cap(1);
            d.set_readers(true);
        }
        let o = run_full_seed(&mut e, &mut d, 1);
        let c = e.world().counters;
        format!(
            "{} 1 {} {:016x} heal {} crashes {} cuts {} lost {} gains {}",
            cfg.name, o.events, o.hash, c.heal, c.crashes, c.cuts, c.lost, c.gains
        )
    });
    // All three at once, so a change that moves them shows each.
    assert_eq!(got.collect::<Vec<_>>(), want.map(|w| w.2));
}

#[test]
fn base_seeds_are_green_and_reach_the_chaos_and_the_scripted_frames() {
    let sum = run(FullConfig::BASE, 1, 30, false);
    let (w, m, s) = (&sum.world, &sum.monitor, &sum.steps);
    assert!(w.crashes > 0 && w.cuts > 0 && w.lost > 0 && w.gains > 30, "{sum:?}");
    assert!(m.forwards > 0 && m.answers > 0 && s.turns > 0, "{sum:?}");
    assert!(s.done > 1000 && s.refused > 0, "{sum:?}");
    assert!(s.snaps > 0 && s.deltas > 0, "{sum:?}");
    // `journal` checks the rows each frame in its pointer form names, and
    // `raft` reads each index a copy applied against the log as written,
    // the replays of each restore among them, over 40 seeds. `world` checked
    // each `Sent`; `leader` each copy's leader known at each tick.
    assert!(m.pointers > 0, "{sum:?}");
    let applies = m.applies + run(FullConfig::BASE, 31, 40, false).monitor.applies;
    assert!(applies > 10_000, "{applies} applies over 40 seeds: {sum:?}");
    assert!(m.sents > 1000 && m.leaders > 10_000, "{sum:?}");
    // `world` paid each wake with its turn.
    assert!(m.turns > 1000 && m.turns == s.turns, "{sum:?}");
    // The scripted frames: a byte flipped and a key named twice are
    // refused; a long `varint`, a whole `i32` as a float and a NaN in
    // another form are taken in their one legal form; another project's
    // `HELLO` is refused.
    assert!(s.scripted > 100, "{sum:?}");
    assert!(m.refused_frames >= 30 && m.legal_again >= 30 && m.other_project > 10, "{sum:?}");
}

#[test]
fn solo_seeds_are_green() {
    let sum = run(FullConfig::SOLO, 1, 30, false);
    let (w, m, s) = (&sum.world, &sum.monitor, &sum.steps);
    assert!(w.crashes > 0 && w.gains > 0 && s.done > 100, "{sum:?}");
    // No cut and no peer; a message lost is one to a server down.
    assert_eq!((w.cuts, m.forwards), (0, 0), "{sum:?}");
}

#[test]
fn local_readers_below_a_small_ring_are_fed_the_log() {
    for cfg in [FullConfig::BASE, FullConfig::SOLO] {
        let sum = run(cfg, 1, 10, true);
        assert!(sum.world.feeds > 100 && sum.world.local_batches > 100, "{}: {sum:?}", cfg.name);
        assert!(sum.monitor.pointers > sum.world.feeds / 2, "{}: each log read's pointer checked: {sum:?}", cfg.name);
    }
}

/// What a run of seeds with Node's Raft reached, summed.
#[derive(Default, Debug)]
struct Disk {
    done: u64,
    crashes: u64,
    flushes: u64,
    rows_lost: u64,
    restores: u64,
    backs: u64,
    /// The monitors' reads of Node's copies: indexes applied, and leaders
    /// known checked after a tick.
    applies: u64,
    leaders: u64,
}

/// Seeds `from..=to` of `cfg`, each green, with Node's Raft's memory cap
/// at `cap` when one is given.
fn run_disk(cfg: FullConfig, from: u64, to: u64, cap: Option<u64>) -> Disk {
    let (mut e, mut d) = world(cfg);
    e.world_mut().set_memory_cap(cap);
    let mut sum = Disk::default();
    for seed in from..=to {
        let _ = run_full_seed(&mut e, &mut d, seed);
        let c = e.world().counters;
        sum.done += d.steps.done;
        sum.crashes += c.crashes;
        sum.flushes += c.flushes;
        sum.rows_lost += c.rows_lost;
        sum.restores += c.restores;
        sum.backs += c.backs;
        let m = e.world().monitor_counts();
        sum.applies += m.applies;
        sum.leaders += m.leaders;
    }
    sum
}

/// `base` and `solo` with Node's Raft (spec/SHELL.md 5.1), each seed green, with writes done, flushes landed, crashes that
/// lose rows no flush covered, and later lives that restore their copies
/// from the journal.
#[test]
fn crashes_lose_rows_and_later_lives_restore_theirs() {
    for cfg in [FullConfig::BASE, FullConfig::SOLO] {
        let sum = run_disk(cfg, 1, 10, None);
        let name = cfg.name;
        assert!(sum.done > 0 && sum.flushes > 0, "{name}: {sum:?}");
        assert!(sum.crashes > 0 && sum.rows_lost > 0, "{name}: crashes that lose rows: {sum:?}");
        assert!(sum.restores > 0, "{name}: later lives restore: {sum:?}");
    }
}

/// The monitors read Node's copies and the logs as written: `raft` each index applied,
/// `leader` each copy's leader known after a tick.
#[test]
fn monitors_read_node_s_copies() {
    for cfg in [FullConfig::BASE, FullConfig::SOLO] {
        let sum = run_disk(cfg, 1, 10, None);
        assert!(sum.applies > 0 && sum.leaders > 0, "{}: {sum:?}", cfg.name);
    }
}

/// `durable`'s bite (spec/SHELL.md 5.1): with the plant `early_mark` the
/// disk posts the durable mark as it writes the rows, before the flush
/// lands, so a copy may apply an entry a majority has not flushed;
/// `durable` turns red within 20 seeds of `disk`. Without it the same seeds
/// are green.
#[test]
fn durable_turns_red_on_an_early_mark_within_20_seeds_of_disk() {
    let (mut e, mut d) = world(FullConfig::DISK);
    for seed in 1..=20 {
        let _ = run_full_seed(&mut e, &mut d, seed);
    }
    let (mut e, mut d) = world(FullConfig::DISK);
    e.world_mut().set_early_mark(true);
    let red = (1..=20).find_map(|seed| {
        let r = std::panic::catch_unwind(core::panic::AssertUnwindSafe(|| run_full_seed(&mut e, &mut d, seed)));
        let p = r.err()?;
        let text = p.downcast_ref::<String>().cloned().or_else(|| p.downcast_ref::<&str>().map(|t| (*t).to_owned()));
        let (w, dr) = world(FullConfig::DISK);
        (e, d) = (w, dr);
        e.world_mut().set_early_mark(true);
        Some((seed, text.unwrap_or_default()))
    });
    let (seed, text) = red.expect("durable is red within 20 seeds of disk with the early mark");
    assert!(text.starts_with("monitor: durable: "), "seed {seed}: {text}");
}

/// The heal waits for each group to have a copy that leads and has applied
/// every entry its log holds (spec/SHELL.md 5.1): on `solo` seeds 167 and
/// 339 the heal ended before a restarted copy led again, and `finish` read
/// a row one version below a write told `done`.
#[test]
fn the_heal_waits_for_a_leader_that_applied_its_log() {
    for seed in [167, 339] {
        let _ = run_disk(FullConfig::SOLO, seed, seed, None);
    }
}

/// With Node's memory cap at 1 byte, a leader keeps no batch above its
/// applied index past a voter's need, so a voter that falls behind is
/// caught up by read-backs, which the world's disk answers from the rows
/// written: every seed green.
#[test]
fn read_backs_are_answered_from_the_rows_written() {
    let sum = run_disk(FullConfig::BASE, 1, 10, Some(1));
    assert!(sum.backs > 0 && sum.done > 0, "{sum:?}");
}

/// With `flow`'s queue capped low, a subscriber's link closes
/// `backpressure` in the step whose frame holds its `END`s, and the
/// client takes the frame before the link's end: the world sends a
/// step's frames before its closes (server/DESIGN.md 2.1, the links).
#[test]
fn a_step_s_frames_go_before_its_closes() {
    let cfg = FullConfig::BASE;
    let (mut ends, mut seeds) = (0, 0);
    for seed in 1..=10 {
        let mut w = FullWorld::new(cfg);
        let mut dials = cfg.dials(Setting::One);
        dials.queue_cap = 4096;
        w.set_dials(dials);
        let mut e = Exec::new(w);
        let mut d = Driver::new(cfg);
        let _ = run_full_seed(&mut e, &mut d, seed);
        ends += d.steps.ends;
        seeds += u64::from(d.steps.ends > 0);
    }
    assert!(ends > 0 && seeds > 0, "{ends} ENDs");
}
