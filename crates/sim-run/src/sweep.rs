//! `lead` and `lead-sweep`: seeds of the leader-path model, one line each, and
//! what a sweep's shard sums at its end.
//!
//! On the kernel's path with calls `lead-sweep` prints, for each
//! configuration, a line `repeats <config> asks <N> seeds <K> first <S>
//! taken <M> taken-seeds <J> taken-first <T>`: the call asks a leader's
//! copy judged a repeat, the seeds with one, and the first such seed; then
//! the same three of the second count, those of them that are copies of a
//! call a leader took, at any time in the seed. `lead-cover` sums them,
//! prints a `repeats` line a configuration and a last line that holds
//! both counts, `ok lead repeats <O>: ...`. It fails when a shard gave no
//! count and, by a line of its own, `FAIL lead repeats-taken`, when the
//! second count is above 0: the stage-D reading's point 3 as the owner's
//! answer wrote it again (models/leader-path, the frame's (m) and (p);
//! V5-52). The first count is printed and judges nothing. `lead` prints both
//! counts of its seeds on its error stream. The cover reads 31 minima
//! there: the page's 33 less the free list's two.

use crate::args::{
    config_healed, flag, heal_dial, on_path, option, panic_text, path_dial, quiet_hook, reading, writes_only_dial, Core,
};
use crate::usage;
use sim::exec::Exec;
use sim::lead::{
    cover_value, run_lead_seed, Config, Counters, LeadWorld, Path, PathTally, Plant, Plantable, StreamOption, MINIMA,
};
use sim::lead_kernel::KernelPath;
use sim::lead_monitor::Seen;
use sim::lead_path::ModelPath;
use sim::rng::mix;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::process::ExitCode;

/// `lead <config> <start> <count> --option <O> [--path P]`: runs the
/// seeds on the path named; a red seed stops the run.
pub(crate) fn lead(args: &[String]) -> ExitCode {
    match path_dial(args, "lead") {
        Some(Core::Model) => lead_on::<ModelPath>(args, Core::Model),
        Some(Core::Kernel) => lead_on::<KernelPath>(args, Core::Kernel),
        None => ExitCode::from(2),
    }
}

/// `lead` on the path `P`.
fn lead_on<P: Path + Plantable>(args: &[String], core: Core) -> ExitCode {
    let num = |i: usize| args.get(i).and_then(|s| s.parse::<u64>().ok());
    let (Some(name), Some(start), Some(count)) = (args.get(1), num(2), num(3)) else { return usage() };
    let Some(oname) = flag(args, "--option") else {
        eprintln!("sim-run lead: --option is required; there is no default option");
        return ExitCode::from(2);
    };
    let Some(opt) = StreamOption::parse(oname).filter(|o| o.built()) else {
        eprintln!("sim-run lead: no stream option {oname} is built");
        return ExitCode::from(2);
    };
    let Some(heal) = heal_dial(args, "lead") else { return ExitCode::from(2) };
    let Some(wo) = writes_only_dial(args, "lead", opt) else { return ExitCode::from(2) };
    let Some(cfg) = config_healed(name, heal, wo) else {
        eprintln!("sim-run lead: no configuration {name} is built");
        return ExitCode::from(2);
    };
    let plant = match flag(args, "--plant") {
        None => Plant::None,
        Some(id) => match Plant::parse(id) {
            Some(p) => p,
            None => {
                eprintln!("sim-run lead: no planted mistake {id}");
                return ExitCode::from(2);
            }
        },
    };
    // A monitor's panic is reported on one line below, not by the hook.
    quiet_hook();
    let new = || {
        let mut w = LeadWorld::<P>::new(cfg, opt);
        w.set_plant(plant);
        Exec::new(w)
    };
    let mut exec = new();
    let mut sum = Counters::default();
    let mut tally = PathTally::default();
    let mut seen = Seen::default();
    let mut order = (0, 0, 0);
    let (mut first_def, mut first_unk): (Earliest, Earliest) = (None, None);
    let (mut repeats, mut taken) = (Counted::default(), Counted::default());
    for seed in start..start + count {
        match catch_unwind(AssertUnwindSafe(|| run_lead_seed(&mut exec, seed))) {
            Ok(o) => {
                println!("{seed} {} {:016x}", o.events, o.hash);
                count_seed(exec.world(), seed, &mut repeats, &mut taken);
                sum.add(&exec.world().counters);
                tally.add(&exec.world().tally());
                seen.add(&exec.world().seen());
                let w = &exec.world().order;
                order = (order.0 + w.after_definite, order.1 + w.after_unknown, order.2 + w.seen);
                earliest(&mut first_def, w.first_definite, seed);
                earliest(&mut first_unk, w.first_unknown, seed);
            }
            Err(p) => {
                println!("FAIL lead {name} {oname} seed {seed}: {}", panic_text(p.as_ref()));
                exec = new();
                let _ = &exec;
                return ExitCode::from(1);
            }
        }
    }
    eprintln!("counts (heal: the longest) {sum:?}");
    eprintln!("path tally {tally:?}");
    eprintln!("monitors compared {seen:?}");
    eprintln!(
        "order: broken after a definite answer {}, after another answer {}, pairs checked {}",
        order.0, order.1, order.2
    );
    eprintln!(
        "order: the earliest break, after a definite answer {first_def:?}, after another {first_unk:?} (seed, tick)"
    );
    let per_mille = |a: u64, b: u64| (a * 1000).checked_div(b).unwrap_or(0);
    eprintln!(
        "calls with a row ended {}, told unknown {} ({} a 1,000); of clients' ended {}, told unknown {} ({} a 1,000); \
         relayed calls answered ok {}",
        sum.calls_ended,
        sum.calls_unknown,
        per_mille(sum.calls_unknown, sum.calls_ended),
        sum.client_calls_ended,
        sum.client_calls_unknown,
        per_mille(sum.client_calls_unknown, sum.client_calls_ended),
        sum.relayed_calls_ok
    );
    // The kernel's record reads these counts (the stage-D reading's point
    // 3, and the frame's (m)). The model's path prints no such line, so
    // its lines do not move.
    if core == Core::Kernel {
        eprintln!(
            "call asks judged a repeat: {}, of them copies of a call a leader took: {}",
            repeats.asks, taken.asks
        );
    }
    let (wo, on) = (reading(wo), on_path(core));
    if heal == Config::BASE.heal_ticks {
        println!("ok lead {name} {oname}: {count} seeds{wo}{on}");
    } else {
        println!("ok lead {name} {oname}: {count} seeds, heal {heal}{wo}{on}");
    }
    ExitCode::SUCCESS
}

/// The earliest break seen in a run of seeds: (tick, seed).
type Earliest = Option<(u32, u64)>;

/// Keeps the earliest break seen, by (tick, seed).
pub(crate) fn earliest(best: &mut Earliest, tick: Option<u32>, seed: u64) {
    if let Some(t) = tick {
        if best.is_none_or(|b| (t, seed) < b) {
            *best = Some((t, seed));
        }
    }
}

/// A `seed@tick` word, or `none`.
fn at_word(b: Option<(u32, u64)>) -> String {
    b.map_or_else(|| "none".to_string(), |(t, s)| format!("{s}@{t}"))
}

/// What each monitor compared, by the name its row on the page uses.
fn seen_rows(s: &Seen) -> [(&'static str, u64); 15] {
    [
        ("judge", s.judge),
        ("append", s.append),
        ("rows", s.rows),
        ("rows-full", s.rows_full),
        ("gain", s.gain),
        ("answers", s.answers),
        ("guard", s.guard),
        ("positions", s.positions),
        ("streams", s.streams),
        ("time", s.time),
        ("current", s.current),
        ("reads", s.reads),
        ("mirror", s.mirror),
        ("order", s.order),
        ("calls", s.calls),
    ]
}

/// `lead-sweep --option O [--shard i/n] [--from S] [--count N] [--configs
/// a,b] [--control] [--writes-only]`: each configuration's seeds of this
/// shard (those whose distance from `from` is `i` modulo `n`). A red seed
/// stops its configuration; the others still run. After each
/// configuration: its counts, as lines `lead-cover` sums, and with
/// `--writes-only` a `world <config> writes-only` line, so the two
/// readings' files are never summed as one. With `--path kernel` the seeds
/// run on the kernel's path, and a `path <config> kernel` line says so.
pub(crate) fn lead_sweep(args: &[String]) -> ExitCode {
    match path_dial(args, "lead-sweep") {
        Some(Core::Model) => sweep_on::<ModelPath>(args, Core::Model),
        Some(Core::Kernel) => sweep_on::<KernelPath>(args, Core::Kernel),
        None => ExitCode::from(2),
    }
}

/// `lead-sweep` on the path `P`.
fn sweep_on<P: Path + Plantable>(args: &[String], core: Core) -> ExitCode {
    let Some((oname, opt)) = option(args, "lead-sweep") else { return ExitCode::from(2) };
    let control = args.iter().any(|a| a == "--control");
    if control != (opt == StreamOption::CONTROL) {
        eprintln!("sim-run lead-sweep: --control goes with the control option ka-c0, and only with it");
        return ExitCode::from(2);
    }
    let num = |name: &str, d: u64| flag(args, name).and_then(|v| v.parse::<u64>().ok()).unwrap_or(d);
    let (from, count) = (num("--from", 1), num("--count", 1000));
    let (shard, shards) = match flag(args, "--shard").and_then(|v| v.split_once('/')) {
        None => (0, 1),
        Some((i, n)) => match (i.parse::<u64>(), n.parse::<u64>()) {
            (Ok(i), Ok(n)) if i < n => (i, n),
            _ => {
                eprintln!("sim-run lead-sweep: --shard is i/n with i below n");
                return ExitCode::from(2);
            }
        },
    };
    let names: Vec<&str> = flag(args, "--configs").map_or_else(|| Config::ALL.to_vec(), |c| c.split(',').collect());
    let Some(heal) = heal_dial(args, "lead-sweep") else { return ExitCode::from(2) };
    let Some(wo) = writes_only_dial(args, "lead-sweep", opt) else { return ExitCode::from(2) };
    quiet_hook();
    let (mut total, mut red) = (0u64, 0u64);
    for name in names {
        let Some(cfg) = config_healed(name, heal, wo) else {
            eprintln!("sim-run lead-sweep: no configuration {name} is built");
            return ExitCode::from(2);
        };
        let new = || Exec::new(LeadWorld::<P>::new(cfg, opt));
        let mut exec = new();
        let (mut sum, mut tally, mut seen) = (Counters::default(), PathTally::default(), Seen::default());
        let (mut order, mut first_def, mut first_unk) = ((0u64, 0u64, 0u64), None, None);
        let (mut ran, mut digest, mut stopped, mut over) = (0u64, 0u64, false, 0u64);
        // The call asks judged a repeat, the seeds with one, and the first;
        // and the same of those that are copies of a call a leader took.
        let (mut repeats, mut taken) = (Counted::default(), Counted::default());
        for seed in (from..from + count).filter(|s| (s - from) % shards == shard) {
            match catch_unwind(AssertUnwindSafe(|| run_lead_seed(&mut exec, seed))) {
                Ok(o) => {
                    let w = exec.world();
                    count_seed(w, seed, &mut repeats, &mut taken);
                    // The seed's line ends with the calm ticks its heal took.
                    println!("{name} {seed} {} {:016x} {}", o.events, o.hash, w.counters.heal);
                    ran += 1;
                    over += u64::from(w.counters.heal > u64::from(Config::BASE.heal_ticks));
                    digest = digest.wrapping_add(mix(seed ^ o.hash.rotate_left(17) ^ (o.events << 40)));
                    sum.add(&w.counters);
                    tally.add(&w.tally());
                    seen.add(&w.seen());
                    let o = &w.order;
                    order = (order.0 + o.after_definite, order.1 + o.after_unknown, order.2 + o.seen);
                    earliest(&mut first_def, o.first_definite, seed);
                    earliest(&mut first_unk, o.first_unknown, seed);
                }
                Err(p) => {
                    println!("FAIL lead sweep {oname} {name} seed {seed}: {}", panic_text(p.as_ref()));
                    red += 1;
                    stopped = true;
                    exec = new();
                    let _ = &exec;
                    break;
                }
            }
        }
        total += ran;
        for m in &MINIMA {
            if let Some(v) = cover_value(m.id, &sum, &tally) {
                println!("cover {name} {} {v}", m.id);
            }
        }
        for (m, n) in seen_rows(&seen) {
            println!("seen {name} {m} {n}");
        }
        println!(
            "order {name} definite {} unknown {} pairs {} first-definite {} first-unknown {}",
            order.0,
            order.1,
            order.2,
            at_word(first_def),
            at_word(first_unk)
        );
        // The longest heal, the heal dial, and the seeds whose heal took
        // more than the page's 200 calm ticks.
        println!("heal {name} {} {heal} {over}", sum.heal);
        println!(
            "calls {name} ended {} unknown {} client-ended {} client-unknown {} relayed-ok {}",
            sum.calls_ended, sum.calls_unknown, sum.client_calls_ended, sum.client_calls_unknown, sum.relayed_calls_ok
        );
        println!("digest {name} {ran} {digest:016x}");
        if wo {
            println!("world {name} writes-only");
        }
        if core == Core::Kernel {
            println!("path {name} kernel");
        }
        if repeats_read(core, wo) {
            println!("{}", repeats_line(name, &repeats, &taken));
        }
        let (wor, on) = (reading(wo), on_path(core));
        if stopped {
            println!("FAIL lead {name} {oname}: stopped by a red seed after {ran} seeds{wor}{on}");
        } else {
            println!("ok lead {name} {oname}: {ran} seeds{wor}{on}");
        }
    }
    let (wo, on) = (reading(wo), on_path(core));
    if red == 0 {
        println!("ok lead sweep {oname}: {total} seeds, 0 red{wo}{on}");
        ExitCode::SUCCESS
    } else {
        println!("FAIL lead sweep {oname}: {total} seeds, {red} red{wo}{on}");
        ExitCode::from(1)
    }
}

/// Whether a run reads the count of call asks judged a repeat: on the
/// kernel's path, with calls (models/leader-path, the stage-D reading's
/// point 3). The model's path prints no line of it, so its files' lines do
/// not move, and a writes-only world makes no call.
pub(crate) fn repeats_read(core: Core, writes_only: bool) -> bool {
    core == Core::Kernel && !writes_only
}

/// A count over a configuration's seeds: what was counted, the seeds
/// where it is above 0, and the first such seed.
#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Counted {
    pub(crate) asks: u64,
    pub(crate) seeds: u64,
    pub(crate) first: Option<u64>,
}

impl Counted {
    /// One seed's count.
    pub(crate) fn add(&mut self, n: u64, seed: u64) {
        if n > 0 {
            self.asks += n;
            self.seeds += 1;
            self.first = self.first.or(Some(seed));
        }
    }

    /// Another shard's count of the same configuration.
    pub(crate) fn sum(&mut self, o: Counted) {
        self.asks += o.asks;
        self.seeds += o.seeds;
        self.first = match (self.first, o.first) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
    }
}

/// One seed's two counts, read from its world at the seed's end (the
/// frame's (m)): the call asks judged a repeat, and of them the copies of
/// a call a leader took. `lead` and `lead-sweep` both read a seed here,
/// and nowhere else.
fn count_seed<P: Path + Plantable>(w: &LeadWorld<P>, seed: u64, repeats: &mut Counted, taken: &mut Counted) {
    repeats.add(w.call_repeats, seed);
    taken.add(w.call_repeats_taken(), seed);
}

/// The fixed words of `lead-sweep`'s `repeats` line, each with its place.
pub(crate) const REPEATS_WORDS: [(usize, &str); 6] =
    [(2, "asks"), (4, "seeds"), (6, "first"), (8, "taken"), (10, "taken-seeds"), (12, "taken-first")];

/// `lead-sweep`'s line of the two counts of a configuration: the call asks
/// judged a repeat, and of them the copies of a call a leader took
/// (models/leader-path, the frame's (g) and (m)).
pub(crate) fn repeats_line(name: &str, repeats: &Counted, taken: &Counted) -> String {
    let first = |c: &Counted| c.first.map_or_else(|| "none".to_string(), |s| s.to_string());
    format!(
        "repeats {name} asks {} seeds {} first {} taken {} taken-seeds {} taken-first {}",
        repeats.asks,
        repeats.seeds,
        first(repeats),
        taken.asks,
        taken.seeds,
        first(taken)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{args, code};
    use sim::lead_kernel::BUILT as KERNEL_BUILT;

    #[test]
    fn a_seeds_two_counts_are_read_from_its_world_each_by_itself() {
        // No seed of the record sends a copy of a call a leader took, so
        // no run of the kernel's path shows the second count above 0, and
        // a runner that wrote 0 for it passed every test. The page's plant
        // s17 makes such copies: a relay that answers `retry`, so the
        // client sends a call a leader took again. Under the pick the copy
        // is judged a repeat, and on these seeds no monitor is red. The
        // kernel's path refuses that plant by name, so the seeds here run
        // on the model's path; the counts are the world's, the same code on
        // both paths.
        let cfg = config_healed("lag", Config::BASE.heal_ticks, false).unwrap();
        let mut w = LeadWorld::<ModelPath>::new(cfg, KERNEL_BUILT);
        w.set_plant(Plant::S17);
        let mut exec = Exec::new(w);
        let (mut repeats, mut taken) = (Counted::default(), Counted::default());
        let mut read = |seed: u64| {
            run_lead_seed(&mut exec, seed);
            count_seed(exec.world(), seed, &mut repeats, &mut taken);
            (repeats, taken)
        };
        let none = Counted::default();
        // Seed 5: no call ask is judged a repeat.
        assert_eq!(read(5), (none, none));
        // Seed 6: two are, and one of them is a copy of a call a leader
        // took. The two counts differ, so neither stands in for the other.
        let (two, one) = (Counted { asks: 2, seeds: 1, first: Some(6) }, Counted { asks: 1, seeds: 1, first: Some(6) });
        assert_eq!(read(6), (two, one));
        // Seed 17: one is, of a call no leader took: the first count
        // alone moves.
        assert_eq!(read(17), (Counted { asks: 3, seeds: 2, first: Some(6) }, one));
        // Seed 22: one more, a copy of a call a leader took.
        let both = (Counted { asks: 4, seeds: 3, first: Some(6) }, Counted { asks: 2, seeds: 2, first: Some(6) });
        assert_eq!(read(22), both);
        assert_eq!(
            repeats_line("lag", &both.0, &both.1),
            "repeats lag asks 4 seeds 3 first 6 taken 2 taken-seeds 2 taken-first 6"
        );
    }

    #[test]
    fn a_seed_on_the_kernels_path_runs_whole() {
        // Every input a writes-only seed gives is built, so such a seed
        // runs whole on the kernel's path. The kernel takes a call a
        // hand-in, and it refuses an ask behind a live call `retry`, as the
        // plain model does under `kag-c0`: a seed that draws calls runs
        // whole too. (tests/kernel.rs reads the lines they print.)
        let a = args(&["lead", "base", "1", "1", "--option", "kag-c0", "--writes-only", "--path", "kernel"]);
        assert_eq!(code(lead(&a)), code(ExitCode::SUCCESS));
        let a = args(&["lead", "calls", "1", "1", "--option", "kag-c0", "--path", "kernel"]);
        assert_eq!(code(lead(&a)), code(ExitCode::SUCCESS));
    }
}
