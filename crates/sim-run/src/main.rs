//! The native runner of the simulator.
//!
//! ```text
//! sim-run seeds <start> <count>          one line per seed: seed, events, trace hash
//! sim-run fresh <start> <count>          the same for the fresh-world scenario
//! sim-run time  <start> <count> <reps>   runs the seeds <reps> times; one line per repeat
//! sim-run lead <config> <start> <count> --option <O> [--plant <P>] [--heal N] [--writes-only] [--path P]
//!                                        the leader-path model: one line per seed,
//!                                        then `ok lead ...` or `FAIL lead ...`
//! sim-run lead-plants --option <O> [--max N] [--only id,...] [--heal N] [--writes-only] [--path P]
//!                                        each built planted mistake on its
//!                                        configuration, then its scenarios;
//!                                        on the kernel's path each kernel
//!                                        plant, a part a process, then T4
//! sim-run kernel-plant <id> <part> --option kag-c0 [--writes-only] [--max N] [--heal N]
//!                                        one part of a kernel plant's row,
//!                                        as `lead-plants --path kernel` runs it
//! sim-run lead-scripts --option <O> [--writes-only] [--path P]
//!                                        each scripted scenario, clean and with
//!                                        each plant that names it
//! sim-run lead-scripts-read --option <O> <file>
//!                                        reads a `lead-scripts --path kernel` run
//!                                        with calls as the kernel's record does
//! sim-run lead-path --option <O> [--path P]
//!                                        the `call-behind` path's counts
//! sim-run lead-sweep --option <O> [--shard i/n] [--from S] [--count N] [--configs a,b] [--control] [--heal N] [--writes-only] [--path P]
//!                                        every configuration's seeds (one shard of
//!                                        them), then per configuration its counts
//! sim-run lead-cover --option <O> [--control] [--sweep-only] [--configs a,b] [--count N] [--writes-only] [--path P] <files...>
//!                                        sums lead-sweep's shard files, checks
//!                                        that each configuration has all its N
//!                                        seeds, and reads each of the page's
//!                                        coverage minima (`--sweep-only`: the
//!                                        sums alone, as for the deep sweep)
//! sim-run lead-dial --option <O> [--from S] [--count N] [--configs a,b]
//!                                        the table dial's check: each seed on the
//!                                        model's path with the dial on, then off
//! sim-run kernel-events [--off <id>]     the kernel's event tables, one line each,
//!                                        then `ok kernel-events ...` or `FAIL ...`
//! ```
//!
//! It needs no Node and folds nothing. The lines of `seeds` are what probe
//! P2's byte check compares with the WASM build's.
//!
//! `--option` names one stream option of models/call-stream, such as
//! `ka-c0`. It has no default.
//!
//! `--heal N` is the end-of-seed heal: at most N calm ticks until every ask
//! has its last answer. Its default is the page's 200. It is a dial for a
//! recorded run, never a new default.
//!
//! `--writes-only` runs the page's writes-only reading (models/leader-path,
//! "Stage B: writes-only"): each call a configuration draws is made a
//! whole-row set, and server code is off. A client still makes every draw,
//! and server code draws as it does in the heal, so a seed changes only
//! where it drew a call. `lead-cover` then reads the 19
//! minima and the monitors of that reading, `lead-scripts` the 10 scripts
//! with no call and no free list, and `lead-scripts` and `lead-plants` the
//! 21 stage-B plants. The control `ka-c0` is read only with calls, so it
//! is refused here. Without the flag nothing changes.
//!
//! `--path model|kernel` names the path each copy runs (the kernel's design,
//! 5.3): the model's own, the default, or the kernel driven through its
//! door. Without the flag nothing changes. `lead`, `lead-sweep`,
//! `lead-cover`, `lead-scripts` and `lead-plants` take the kernel's path;
//! on it a `lead-sweep` file says so in a `path <config> kernel` line, so
//! the two paths' files are never summed as one, and each mode's last line
//! ends `, kernel path`. On the kernel's path `lead-scripts` runs each
//! scenario with no plant only: the kernel's plants run their scripts in
//! `lead-plants`. Since step D4 `lead-path` takes the kernel's path too.
//! Since step B8 a writes-only seed or
//! script runs whole on the kernel's path. Since step D2 the kernel has
//! built every input, a call's and a hand-in's among them, so no run
//! stops at an input. Since step D3 the kernel refuses an ask behind a
//! live call `retry`, as the plain model does under `kag-c0`, so a seed
//! or a script with calls runs whole too. The control `ka-c0` runs on the
//! kernel's path as well: its copies run with `stream-numbers.16` switched
//! off for the whole run, and take no kernel plant (the switch holds one
//! rule id).
//!
//! `lead-plants --path kernel` (step B9) runs the kernel's plants, one row
//! a rule id, on `kag-c0`: with `--writes-only` `KERNEL_PLANTS`, the 30 ids
//! of the design's 4.1, and since step D4, with calls, `KERNEL_PLANTS_CALLS`,
//! the 34 rows of the page's record (the design's 4.2). `--only` names rule
//! ids. Each part of a row, a configuration's seeds or a script, runs in a
//! process of its own (`kernel-plant`) with the id switched off and
//! `RULE_HIT_FILE` naming a fresh file, so a part counts as caught only if
//! its own process reached the id's marker (the hit proof). A part is
//! caught when its first panic is a monitor of its row or a kernel fault
//! naming an id its row names, or, for `row-store.2`, when its minimum
//! falls under its floor with the id off and meets it with every rule on.
//! A row is caught when every part is; a row counted only if reached
//! (`shape-rule.3`, and writes-only `stream-numbers.8`) is "unproven" when
//! no part reached it. The run ends with T4: the ids caught of the rows it
//! read, against 85 % of them rounded up: 26 of 30 writes-only, 29 of 34
//! with calls.
//!
//! With calls it then runs the page's plants that switch nothing in the
//! kernel, the client's s01 and s02 and the world's s13, on the kernel's
//! path with every rule on: each by its own row on the page, in this
//! process, as the model's plants run, and `--only` takes their ids too.
//! It prints the count of the page's plants caught, of the 30 that can
//! run on the kernel: a plant on a switch is caught when every row that
//! carries it is. For the control `ka-c0` it runs s01 and s02 alone, and
//! no kernel plant: the control's one switch is in use.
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
//!
//! `lead-scripts-read` reads the lines of a `lead-scripts --path kernel`
//! run with calls, from a file. That run ends `FAILED lead scripts <O>: 20
//! of 21, kernel path` with exit 1, since `remove-add-write` needs the
//! free list (slice 3). This mode passes only when the file is exactly
//! that: 20 scripts pass, each of the page's but that one, the one `FAIL`
//! line is `remove-add-write`'s, holding the removed place back, and the
//! last line is that one. Then it ends `ok lead scripts-read ...`; else
//! `FAILED lead scripts-read ...` and exit 1.
//!
//! `lead-dial` is the check of the model's table dial (the kernel's design,
//! 5.3; models/leader-path, the stage-D reading's point 4). The dial,
//! `Config::call_table`, is on in every configuration: a copy of a call
//! whose run is live waits for that run's answer. The kernel builds no such
//! table in slice 1, so a world on the kernel's path runs its model with
//! the dial off, and no flag of this runner turns it on there. This mode
//! shows that the dial moves nothing on the model's own path: each seed,
//! 1 to 100 unless `--from` and `--count` say otherwise, of each
//! configuration runs with the dial on, then with it off, and the two runs
//! must give the same events and the same trace hash. It prints one line a
//! configuration, with the digest of its seeds' lines with the dial on, as
//! `lead-sweep` sums it; one line for each seed that differs or is red; and
//! `ok lead dial <O>: N seeds, 0 differ`, or `FAIL lead dial ...` and exit
//! code 1. It runs the model's path only, with calls.
//!
//! `kernel-events` runs the kernel's event tables (the design, 5.2) with
//! every rule on. With `--off <id>` it runs each table with every rule on
//! and then with that rule off, in this one process: it ends `ok` only if
//! every table is green with every rule on and some table goes red with the
//! rule off, so the rule is seen to bite before the world can run it (the
//! design's gate 10). As the `rule` crate's `switch-env` gives, a file named
//! by `RULE_HIT_FILE` is made when that rule's marker is first reached.
//! `RULE_OFF` switches nothing in any mode: the kernel's path and the tables
//! set the switch before each call into the kernel, so it is never read,
//! and `lead-plants` takes it out of each part's environment.

use sim::exec::{Chaos, Exec, Outcome};
use sim::full::{FullConfig, FullWorld, Setting};
use sim::full_client::{run_full_seed, Driver};
use sim::kernel_events::{Table, TABLES};
use sim::lead::{
    cover_value, run_lead_seed, Config, Counters, KernelPlantRow, LeadWorld, Path, PathTally, Plant, PlantRow,
    Plantable, StreamOption, KERNEL_PLANTS, KERNEL_PLANTS_CALLS, KERNEL_WORLD_PLANTS, MINIMA, MINIMA_FREE_LIST,
    MINIMA_WRITES_ONLY, PLANTS,
};
use sim::lead_kernel::{door_steps, KernelPath, BUILT as KERNEL_BUILT};
use sim::lead_monitor::Seen;
use sim::lead_path::ModelPath;
use sim::lead_script::{call_behind, scenario, SCENARIOS, SCRIPTS_WRITES_ONLY};
use sim::p2::{fresh, NoSink, P2World};
use sim::rng::mix;
use std::collections::BTreeMap;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::process::{Command, ExitCode, Stdio};
use std::time::Instant;

fn usage() -> ExitCode {
    eprintln!(
        "usage: sim-run seeds|fresh <start> <count>\n       sim-run time <start> <count> <reps>\n       \
         sim-run lead <config> <start> <count> --option <O>"
    );
    ExitCode::from(2)
}

/// The text of a panic, from its payload.
fn panic_text(p: &(dyn std::any::Any + Send)) -> String {
    match (p.downcast_ref::<String>(), p.downcast_ref::<&str>()) {
        (Some(s), _) => s.clone(),
        (None, Some(s)) => (*s).to_string(),
        (None, None) => "a panic with no message".to_string(),
    }
}

/// Quiets the panic hook for a mode that catches a seed's, a script's or a
/// table's panic and reports it on its own line. A unit test keeps the test
/// binary's hook, which every test shares: a quiet one would hide the
/// message of any test that fails after it.
fn quiet_hook() {
    #[cfg(not(test))]
    std::panic::set_hook(Box::new(|_| {}));
}

/// The value after a flag such as `--option`.
fn flag<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).map(String::as_str)
}

/// The heal dial: `--heal N` calm ticks at the end of each seed, or the
/// page's 200 when the flag is not given. None, after a word on stderr, when
/// N is not a number above 0.
fn heal_dial(args: &[String], mode: &str) -> Option<u32> {
    match flag(args, "--heal") {
        None => Some(Config::BASE.heal_ticks),
        Some(v) => match v.parse::<u32>() {
            Ok(n) if n > 0 => Some(n),
            _ => {
                eprintln!("sim-run {mode}: --heal is a number of calm ticks above 0");
                None
            }
        },
    }
}

/// A configuration by its name on the page, with the heal dial and the
/// writes-only reading's switch.
fn config_healed(name: &str, heal: u32, writes_only: bool) -> Option<Config> {
    Config::named(name).map(|c| Config { heal_ticks: heal, writes_only, ..c })
}

/// The writes-only switch: `--writes-only`. None, after a word on stderr,
/// with the control option, which is read only with calls.
fn writes_only_dial(args: &[String], mode: &str, opt: StreamOption) -> Option<bool> {
    let on = args.iter().any(|a| a == "--writes-only");
    if on && opt == StreamOption::CONTROL {
        eprintln!("sim-run {mode}: --writes-only runs no control: ka-c0 is read only with calls");
        return None;
    }
    Some(on)
}

/// The end of a mode's last line: `, writes-only` for that reading.
fn reading(writes_only: bool) -> &'static str {
    if writes_only {
        ", writes-only"
    } else {
        ""
    }
}

/// The path each copy runs (`--path`): the model's own, or the kernel's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Core {
    Model,
    Kernel,
}

/// The path dial: `--path model|kernel`, the model's when the flag is not
/// given. None, after a word on stderr, for any other word or none.
fn path_dial(args: &[String], mode: &str) -> Option<Core> {
    let given = args.iter().any(|a| a == "--path");
    match flag(args, "--path") {
        None if !given => Some(Core::Model),
        Some("model") => Some(Core::Model),
        Some("kernel") => Some(Core::Kernel),
        w => {
            eprintln!("sim-run {mode}: --path is model or kernel, not {}", w.unwrap_or("nothing"));
            None
        }
    }
}

/// The end of a mode's last line: `, kernel path` on the kernel's path.
fn on_path(core: Core) -> &'static str {
    match core {
        Core::Model => "",
        Core::Kernel => ", kernel path",
    }
}

/// Runs `run`, and says whether it was the kernel's where the runner
/// names it so: on the kernel's path a run puts steps through the kernel's
/// door, and `steps` reads how many went through so far (the runner gives
/// `door_steps`). `lead-path` and the client's and the world's plants
/// print the same lines on both paths, so without this only the label
/// would say "kernel": the model's path run under the kernel's name
/// passed every test (found at a review of step D4).
fn held_to_the_kernel<T>(core: Core, steps: impl Fn() -> u64, run: impl FnOnce() -> T) -> (T, bool) {
    let before = steps();
    let r = run();
    (r, core == Core::Model || steps() > before)
}

/// What a line says of a run named the kernel's that was not.
const NOT_THE_KERNELS: &str = "no step went through the kernel's door, so the run was not the kernel's";

/// `lead <config> <start> <count> --option <O> [--path P]`: runs the
/// seeds on the path named; a red seed stops the run.
fn lead(args: &[String]) -> ExitCode {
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
                line(seed, o);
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
fn earliest(best: &mut Earliest, tick: Option<u32>, seed: u64) {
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
fn lead_sweep(args: &[String]) -> ExitCode {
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
fn repeats_read(core: Core, writes_only: bool) -> bool {
    core == Core::Kernel && !writes_only
}

/// A count over a configuration's seeds: what was counted, the seeds
/// where it is above 0, and the first such seed.
#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
struct Counted {
    asks: u64,
    seeds: u64,
    first: Option<u64>,
}

impl Counted {
    /// One seed's count.
    fn add(&mut self, n: u64, seed: u64) {
        if n > 0 {
            self.asks += n;
            self.seeds += 1;
            self.first = self.first.or(Some(seed));
        }
    }

    /// Another shard's count of the same configuration.
    fn sum(&mut self, o: Counted) {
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
const REPEATS_WORDS: [(usize, &str); 6] =
    [(2, "asks"), (4, "seeds"), (6, "first"), (8, "taken"), (10, "taken-seeds"), (12, "taken-first")];

/// `lead-sweep`'s line of the two counts of a configuration: the call asks
/// judged a repeat, and of them the copies of a call a leader took
/// (models/leader-path, the frame's (g) and (m)).
fn repeats_line(name: &str, repeats: &Counted, taken: &Counted) -> String {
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

/// The sums of a configuration over `lead-sweep`'s shard files.
#[derive(Default)]
struct Swept {
    seeds: u64,
    red: u64,
    stopped: bool,
    cover: BTreeMap<String, u64>,
    seen: BTreeMap<String, u64>,
    order: (u64, u64, u64),
    first_def: Option<(u32, u64)>,
    first_unk: Option<(u32, u64)>,
    heal: u64,
    /// The heal dials the shards ran with, and their seeds whose heal took
    /// more than the page's 200 calm ticks.
    dials: std::collections::BTreeSet<u64>,
    over: u64,
    digest: u64,
    /// The shards that ran the configuration (its `digest` lines), of them
    /// those that ran it writes-only (its `world` lines), and those that
    /// ran it on the kernel's path (its `path` lines).
    shards: u64,
    writes_only: u64,
    kernel: u64,
    /// The call asks judged a repeat, of them the copies of a call a
    /// leader took, and the shards that gave both counts (its `repeats`
    /// lines).
    repeats: Counted,
    taken: Counted,
    repeat_shards: u64,
}

/// Reads one shard file of `lead-sweep` into the sums by configuration.
/// Only a line that names one of the page's configurations in its place is
/// read. So no `FAIL` line is ever read as a configuration: not a shard's
/// last line (`FAIL lead sweep <O>: N seeds, R red`), and not a line whose
/// word in that place is anything else.
fn read_shard(text: &str, by: &mut BTreeMap<String, Swept>) {
    for l in text.lines() {
        let w: Vec<&str> = l.split_whitespace().collect();
        let num = |i: usize| w.get(i).and_then(|x| x.parse::<u64>().ok()).unwrap_or(0);
        // The configuration named at place `i`, if it is one of the page's.
        let config = |i: usize| w.get(i).copied().filter(|c| Config::ALL.contains(c));
        let at = |i: usize, word: &str| w.get(i) == Some(&word);
        match w.first().copied() {
            Some("cover") if w.len() == 4 => {
                if let Some(c) = config(1) {
                    *by.entry(c.into()).or_default().cover.entry(w[2].into()).or_default() += num(3);
                }
            }
            Some("seen") if w.len() == 4 => {
                if let Some(c) = config(1) {
                    *by.entry(c.into()).or_default().seen.entry(w[2].into()).or_default() += num(3);
                }
            }
            Some("order") if w.len() == 12 => {
                if let Some(c) = config(1) {
                    let s = by.entry(c.into()).or_default();
                    s.order = (s.order.0 + num(3), s.order.1 + num(5), s.order.2 + num(7));
                    if let Some(b) = read_at(w[9]) {
                        s.first_def = Some(s.first_def.map_or(b, |a| a.min(b)));
                    }
                    if let Some(b) = read_at(w[11]) {
                        s.first_unk = Some(s.first_unk.map_or(b, |a| a.min(b)));
                    }
                }
            }
            // `heal <config> <longest> <dial> <over 200>`.
            Some("heal") if w.len() == 5 => {
                if let Some(c) = config(1) {
                    let s = by.entry(c.into()).or_default();
                    s.heal = s.heal.max(num(2));
                    s.dials.insert(num(3));
                    s.over += num(4);
                }
            }
            Some("digest") if w.len() == 4 => {
                if let Some(c) = config(1) {
                    let s = by.entry(c.into()).or_default();
                    s.seeds += num(2);
                    s.shards += 1;
                    s.digest = s.digest.wrapping_add(u64::from_str_radix(w[3], 16).unwrap_or(0));
                }
            }
            // `world <config> writes-only`: the shard ran it writes-only.
            Some("world") if w.len() == 3 && at(2, "writes-only") => {
                if let Some(c) = config(1) {
                    by.entry(c.into()).or_default().writes_only += 1;
                }
            }
            // `path <config> kernel`: the shard ran it on the kernel's path.
            Some("path") if w.len() == 3 && at(2, "kernel") => {
                if let Some(c) = config(1) {
                    by.entry(c.into()).or_default().kernel += 1;
                }
            }
            // `repeats <config> asks <N> seeds <K> first <S or none> taken
            // <M> taken-seeds <J> taken-first <T or none>`: the call asks
            // the shard's seeds judged a repeat, and of them the copies of
            // a call a leader took. A line whose numbers do not read, or
            // one without the second count, is no count: its shard gave
            // none.
            Some("repeats") if w.len() == 14 && REPEATS_WORDS.iter().all(|(i, word)| at(*i, word)) => {
                let read = |i: usize| w[i].parse::<u64>().ok();
                let seed = |i: usize| if w[i] == "none" { Some(None) } else { read(i).map(Some) };
                let counted = |i: usize| Some(Counted { asks: read(i)?, seeds: read(i + 2)?, first: seed(i + 4)? });
                if let (Some(c), Some(repeats), Some(taken)) = (config(1), counted(3), counted(9)) {
                    let s = by.entry(c.into()).or_default();
                    s.repeats.sum(repeats);
                    s.taken.sum(taken);
                    s.repeat_shards += 1;
                }
            }
            // A red seed: `FAIL lead sweep <O> <config> seed <s>: ...`.
            Some("FAIL") if at(1, "lead") && at(2, "sweep") && at(5, "seed") => {
                if let Some(c) = config(4) {
                    by.entry(c.into()).or_default().red += 1;
                }
            }
            // A configuration a red seed stopped: `FAIL lead <config> <O>:
            // stopped ...`.
            Some("FAIL") if at(1, "lead") && at(4, "stopped") => {
                if let Some(c) = config(2) {
                    by.entry(c.into()).or_default().stopped = true;
                }
            }
            // Every other line adds nothing: a seed's line, an `ok` line, a
            // shard's last line.
            _ => {}
        }
    }
}

/// A `seed@tick` word back into (tick, seed).
fn read_at(w: &str) -> Option<(u32, u64)> {
    let (s, t) = w.split_once('@')?;
    Some((t.parse().ok()?, s.parse().ok()?))
}

/// The monitors whose rows say they compare in every configuration (the
/// `mirror` monitor only where a listener is: `listen`). In the writes-only
/// reading `calls` compares nothing, and `reads` only in `listen`.
const EVERYWHERE: [&str; 14] = [
    "judge",
    "append",
    "rows",
    "rows-full",
    "gain",
    "answers",
    "guard",
    "positions",
    "streams",
    "time",
    "current",
    "reads",
    "order",
    "calls",
];

/// The monitors that must compare something in a configuration: those of
/// `EVERYWHERE`, and `mirror` in `listen`. The writes-only reading
/// (models/leader-path, "Stage B: writes-only") has no calls, so it asks
/// nothing of `calls`, and of `reads` only in `listen`, where the stand-in
/// reads: elsewhere only handlers read.
fn monitors_wanted(config: &str, writes_only: bool) -> Vec<&'static str> {
    let listen = config == "listen";
    EVERYWHERE
        .iter()
        .copied()
        .filter(|m| !writes_only || (*m != "calls" && (*m != "reads" || listen)))
        .chain(listen.then_some("mirror"))
        .collect()
}

/// What is wrong with the world the shards ran, one phrase each: with the
/// writes-only reading, a configuration with a shard run with calls;
/// without it, one with a shard run writes-only. So the two readings'
/// files are never summed as one.
fn world_gaps(by: &BTreeMap<String, Swept>, writes_only: bool) -> Vec<String> {
    by.iter()
        .filter_map(|(n, s)| {
            let (other, how) = if writes_only {
                (s.shards.saturating_sub(s.writes_only), "with calls")
            } else {
                (s.writes_only, "writes-only")
            };
            (other > 0).then(|| format!("{n} has {other} of its {} shards run {how}", s.shards))
        })
        .collect()
}

/// What is wrong with the path the shards ran, one phrase each: on the
/// kernel's path, a configuration with a shard run on the model's; on the
/// model's, one with a shard run on the kernel's. So the two paths' files
/// are never summed as one.
fn path_gaps(by: &BTreeMap<String, Swept>, core: Core) -> Vec<String> {
    by.iter()
        .filter_map(|(n, s)| {
            let (other, how) = match core {
                Core::Kernel => (s.shards.saturating_sub(s.kernel), "on the model's path"),
                Core::Model => (s.kernel, "on the kernel's path"),
            };
            (other > 0).then(|| format!("{n} has {other} of its {} shards run {how}", s.shards))
        })
        .collect()
}

/// The option a shard file ran, as its own last line names it: `lead-sweep`
/// ends each shard `ok lead sweep <O>: ...` or `FAIL lead sweep <O>: ...`.
/// None when the file's last line is no such line: a red seed's line has
/// no colon after the option, and a shard cut short ends with another line.
fn shard_option(text: &str) -> Option<&str> {
    let w: Vec<&str> = text.lines().last()?.split_whitespace().collect();
    match w.as_slice() {
        ["ok" | "FAIL", "lead", "sweep", o, ..] => o.strip_suffix(':'),
        _ => None,
    }
}

/// What is wrong with the option a shard file ran, if anything: another
/// option than the cover is asked for, or none named (models/leader-path,
/// the frame's (n)). So one option's shards are never summed as another's.
fn option_gap(file: &str, text: &str, oname: &str) -> Option<String> {
    match shard_option(text) {
        Some(o) if o == oname => None,
        Some(o) => Some(format!("the shard {file} ran {o}, not {oname}")),
        None => Some(format!("the shard {file} does not end with a sweep's last line")),
    }
}

/// What is wrong with the `order` counts of an option under test, one
/// phrase a configuration: a count after a definite answer above 0 (the
/// frame's (n); the page's condition 2). The `order` monitor stops such a
/// seed in its sweep; this holds the cover's own line to it. The control
/// is not under test: its count must be above 0, and its minimum reads it.
fn order_gaps(by: &BTreeMap<String, Swept>, oname: &str, control: bool) -> Vec<String> {
    by.iter()
        .filter(|(_, s)| !control && s.order.0 > 0)
        .map(|(n, s)| format!("{n} has {} pairs broken after a definite answer, and {oname} is under test", s.order.0))
        .collect()
}

/// What is wrong with the seeds the shards hold, one phrase each: a
/// configuration asked for (`names`) that is missing, or that has fewer or
/// more than `count` seeds when no red seed stopped it, and a configuration
/// that was not asked for. So a shard that died part way, or a
/// configuration left out, never passes as a clean sweep.
fn seed_gaps(by: &BTreeMap<String, Swept>, names: &[&str], count: u64) -> Vec<String> {
    let mut gaps = Vec::new();
    for n in names {
        match by.get(*n) {
            None => gaps.push(format!("{n} was not run")),
            Some(s) if s.red == 0 && !s.stopped && s.seeds != count => {
                gaps.push(format!("{n} ran {} of its {count} seeds", s.seeds));
            }
            Some(_) => {}
        }
    }
    for n in by.keys().filter(|n| !names.contains(&n.as_str())) {
        gaps.push(format!("{n} was not asked for"));
    }
    gaps
}

/// `lead-cover --option O [--control] [--sweep-only] [--configs a,b]
/// [--count N] [--writes-only] files...`: sums the shards, checks that each
/// configuration asked for (by default the page's eight) has all its `N`
/// seeds (by default 1,000), reads each minimum of the page in its
/// configuration, checks that every monitor compared something where its
/// row says it should, and, for the control, that its `order` count after a
/// definite answer in `calls` is above 0. With `--writes-only`: every
/// shard ran writes-only, and the minima and monitors are that reading's.
/// On either path: every shard file ends with `lead-sweep`'s last line for
/// this option, and for an option under test no configuration has an
/// `order` count after a definite answer above 0.
/// With `--path kernel`: every shard ran on the kernel's path, and the
/// scripted minimum is read from its script run on the kernel's path.
/// There, with calls, it also sums the shards' counts of call asks judged
/// a repeat, and of those that are copies of a call a leader took: each
/// must be 0, with both counts from every shard (`--sweep-only` too). And
/// it reads 31 minima: the page's less the free list's two.
fn lead_cover(args: &[String]) -> ExitCode {
    let Some((oname, opt)) = option(args, "lead-cover") else { return ExitCode::from(2) };
    let Some(core) = path_dial(args, "lead-cover") else { return ExitCode::from(2) };
    let control = args.iter().any(|a| a == "--control");
    if control != (opt == StreamOption::CONTROL) {
        eprintln!("sim-run lead-cover: --control goes with the control option ka-c0, and only with it");
        return ExitCode::from(2);
    }
    let Some(wo) = writes_only_dial(args, "lead-cover", opt) else { return ExitCode::from(2) };
    let sweep_only = args.iter().any(|a| a == "--sweep-only");
    let names: Vec<&str> = flag(args, "--configs").map_or_else(|| Config::ALL.to_vec(), |c| c.split(',').collect());
    let Some(count) = flag(args, "--count").map_or(Some(1000), |v| v.parse::<u64>().ok()) else {
        eprintln!("sim-run lead-cover: --count is a number of seeds");
        return ExitCode::from(2);
    };
    let mut files = Vec::new();
    let mut skip = false;
    for a in args.iter().skip(1) {
        if skip {
            skip = false;
        } else if a == "--option" || a == "--configs" || a == "--count" || a == "--path" {
            skip = true;
        } else if !a.starts_with("--") {
            files.push(a.clone());
        }
    }
    let mut by: BTreeMap<String, Swept> = BTreeMap::new();
    let mut others = Vec::new();
    for f in &files {
        let Ok(text) = std::fs::read_to_string(f) else {
            eprintln!("sim-run lead-cover: cannot read {f}");
            return ExitCode::from(2);
        };
        others.extend(option_gap(f, &text, &oname));
        read_shard(&text, &mut by);
    }
    let mut gaps = seed_gaps(&by, &names, count);
    gaps.extend(world_gaps(&by, wo));
    gaps.extend(path_gaps(&by, core));
    gaps.extend(others);
    gaps.extend(order_gaps(&by, &oname, control));
    let (wor, on) = (reading(wo), on_path(core));
    let (mut seeds, mut red) = (0, 0);
    for (name, s) in &by {
        seeds += s.seeds;
        red += s.red;
        let dials: Vec<String> = s.dials.iter().map(u64::to_string).collect();
        println!(
            "sweep {name} {oname}: {} seeds, {} red, digest {:016x}, longest heal {} of {}, over 200: {}",
            s.seeds,
            s.red,
            s.digest,
            s.heal,
            dials.join("/"),
            s.over
        );
        let w = |b: Option<(u32, u64)>| b.map_or_else(|| "none".to_string(), |(t, s)| format!("seed {s} (tick {t})"));
        println!(
            "order {name} {oname}: broken after a definite answer {}, after another answer {}, pairs checked {}; earliest break after a definite answer: {}; after another: {}",
            s.order.0,
            s.order.1,
            s.order.2,
            w(s.first_def),
            w(s.first_unk)
        );
        if repeats_read(core, wo) {
            let first = |c: &Counted| c.first.map_or_else(|| "none".to_string(), |s| format!("seed {s}"));
            println!(
                "repeats {name} {oname}: call asks judged a repeat {}, in {} of {} seeds; the first such seed: {}; \
                 of them copies of a call a leader took {}, in {} seeds; the first such seed: {}",
                s.repeats.asks,
                s.repeats.seeds,
                s.seeds,
                first(&s.repeats),
                s.taken.asks,
                s.taken.seeds,
                first(&s.taken)
            );
        }
    }
    // A heal dial other than the page's 200 is named on the last line.
    let dials: std::collections::BTreeSet<u64> = by.values().flat_map(|s| s.dials.iter().copied()).collect();
    let dial = if dials.iter().all(|d| *d == u64::from(Config::BASE.heal_ticks)) {
        String::new()
    } else {
        format!(", heal {}", dials.iter().map(u64::to_string).collect::<Vec<_>>().join("/"))
    };
    // A configuration whose seeds do not add up is no sweep at all.
    for g in &gaps {
        println!("FAIL lead sweep {oname}: {g}");
    }
    let whole = red == 0 && gaps.is_empty();
    if whole {
        println!("ok lead sweep {oname}: {seeds} seeds, 0 red{dial}{wor}{on}");
    } else {
        println!("FAIL lead sweep {oname}: {seeds} seeds, {red} red{dial}{wor}{on}");
    }
    // No copy of a call a leader took judged a repeat (the stage-D reading's
    // point 3 as written again, V5-52; the frame's (m) and (p)), with both
    // counts read where the shards count them. The first count judges
    // nothing.
    let whole = whole && (!repeats_read(core, wo) || repeats_good(&by, &oname, seeds));
    if sweep_only {
        return if whole { ExitCode::SUCCESS } else { ExitCode::from(1) };
    }
    // The coverage minima. The kernel's path builds no free list before
    // slice 3, so with calls it does not read the free list's two.
    let no_free_list = core == Core::Kernel && !wo;
    let (mut met, mut all) = (0, 0);
    for m in MINIMA.iter().filter(|m| {
        !(control && m.under_test)
            && (!wo || MINIMA_WRITES_ONLY.contains(&m.id))
            && !(no_free_list && MINIMA_FREE_LIST.contains(&m.id))
    }) {
        all += 1;
        let (value, note) = if m.config == "transfer-drop" {
            match run_scenario(core, "transfer-drop", Plant::None, opt) {
                Ok(Ok(what)) => (what.split_whitespace().next().and_then(|n| n.parse::<u64>().ok()), String::new()),
                Ok(Err(e)) => (None, format!(" ({e})")),
                Err(msg) => (None, format!(" ({msg})")),
            }
        } else {
            match by.get(m.config) {
                Some(s) if s.red == 0 && !s.stopped => (s.cover.get(m.id).copied(), String::new()),
                Some(_) => (None, " (its configuration was stopped by a red seed)".to_string()),
                None => (None, " (its configuration was not run)".to_string()),
            }
        };
        let good = value.is_some_and(|v| v >= m.min);
        met += u32::from(good);
        println!(
            "minimum {} in {}: {} of at least {}: {}{note}  ({})",
            m.id,
            m.config,
            value.map_or_else(|| "-".to_string(), |v| v.to_string()),
            m.min,
            if good { "met" } else { "MISSED" },
            m.words
        );
    }
    if control {
        all += 1;
        let d = by.get("calls").filter(|s| s.red == 0 && !s.stopped).map(|s| s.order.0);
        let good = d.is_some_and(|d| d > 0);
        met += u32::from(good);
        println!(
            "minimum control-order in calls: {} of at least 1: {}  (the control's order count after a definite answer)",
            d.map_or_else(|| "-".to_string(), |v| v.to_string()),
            if good { "met" } else { "MISSED" }
        );
    }
    // A monitor that compared nothing where its row says it should.
    let mut idle = Vec::new();
    for (name, s) in &by {
        for m in monitors_wanted(name, wo) {
            if s.seen.get(m).copied().unwrap_or(0) == 0 {
                idle.push(format!("{m} in {name}"));
            }
        }
    }
    if idle.is_empty() {
        println!("ok lead monitors {oname}: every monitor compared in every configuration its row names{wor}{on}");
    } else {
        println!("FAIL lead monitors {oname}: compared nothing: {}", idle.join(", "));
    }
    if met == all && idle.is_empty() && whole {
        println!("ok lead cover {oname}: {met} of {all} minima met{wor}{on}");
        ExitCode::SUCCESS
    } else {
        println!("FAILED lead cover {oname}: {met} of {all} minima met{wor}{on}");
        ExitCode::from(1)
    }
}

/// The lines of the two counts over a sweep's shards, and whether they are
/// good: no copy of a call a leader took judged a repeat (the stage-D
/// reading's point 3 as written again, V5-52; the frame's (m) and (p)),
/// with both counts from every shard of every configuration. Each of the
/// two fails by itself, with a line of its own: a shard with no count; the
/// second count above 0, as `FAIL lead repeats-taken`. The first count
/// judges nothing: above 0 it is printed in the last line, which holds
/// both counts and begins `ok` unless one of the two has failed.
fn repeats_good(by: &BTreeMap<String, Swept>, oname: &str, seeds: u64) -> bool {
    let mut all = (Counted::default(), Counted::default());
    for s in by.values() {
        all.0.sum(s.repeats);
        all.1.sum(s.taken);
    }
    let (asks, taken) = (all.0, all.1);
    let firsts = |of: &dyn Fn(&Swept) -> Option<u64>| {
        let f: Vec<String> =
            by.iter().filter_map(|(name, s)| of(s).map(|seed| format!("{name} seed {seed}"))).collect();
        f.join(", ")
    };
    let mut good = true;
    for (name, s) in by.iter().filter(|(_, s)| s.repeat_shards != s.shards) {
        good = false;
        println!(
            "FAIL lead repeats {oname}: {name} has a count from {} of its {} shards, kernel path",
            s.repeat_shards, s.shards
        );
    }
    if taken.asks > 0 {
        good = false;
        println!(
            "FAIL lead repeats-taken {oname}: {} copies of a call a leader took judged a repeat in {} of {seeds} seeds, kernel path; the first of each configuration: {}",
            taken.asks,
            taken.seeds,
            firsts(&|s| s.taken.first)
        );
    }
    if asks.asks > 0 {
        let word = if good { "ok" } else { "FAIL" };
        println!(
            "{word} lead repeats {oname}: {} call asks judged a repeat in {} of {seeds} seeds, {} of them copies of a call a leader took, kernel path; the first of each configuration: {}",
            asks.asks,
            asks.seeds,
            taken.asks,
            firsts(&|s| s.repeats.first)
        );
    } else if good {
        println!(
            "ok lead repeats {oname}: 0 call asks judged a repeat in {seeds} seeds, 0 of them copies of a call a leader took, kernel path"
        );
    }
    good
}

/// The monitor a panic names: the word after `monitor: `, or the whole
/// message in brackets when it names none.
fn monitor_of(msg: &str) -> String {
    match msg.strip_prefix("monitor: ") {
        Some(rest) => rest.split(':').next().unwrap_or("").to_string(),
        None => format!("[{msg}]"),
    }
}

/// The stream option a mode needs; there is no default.
fn option(args: &[String], mode: &str) -> Option<(String, StreamOption)> {
    let Some(name) = flag(args, "--option") else {
        eprintln!("sim-run {mode}: --option is required; there is no default option");
        return None;
    };
    let Some(opt) = StreamOption::parse(name).filter(|o| o.built()) else {
        eprintln!("sim-run {mode}: no stream option {name} is built");
        return None;
    };
    Some((name.to_string(), opt))
}

/// Runs a scripted scenario on the path named: `Ok(Ok(what))` when it
/// passed, `Ok(Err(why))` when it did not reach its point, `Err(message)`
/// when something panicked.
fn run_scenario(core: Core, name: &str, plant: Plant, opt: StreamOption) -> Result<Result<String, String>, String> {
    let run = || match core {
        Core::Model => scenario::<ModelPath>(name, plant, opt),
        Core::Kernel => scenario::<KernelPath>(name, plant, opt),
    };
    match catch_unwind(AssertUnwindSafe(run)) {
        Ok(Ok(r)) => Ok(Ok(r.what)),
        Ok(Err(e)) => Ok(Err(e)),
        Err(p) => Err(panic_text(p.as_ref())),
    }
}

/// `lead-scripts --option O [--writes-only] [--path P]`: every scenario
/// with no plant, then with each built plant that names it. With
/// `--writes-only`: the 10 scenarios with no call and no free list, and the
/// stage-B plants. With `--path kernel`: each scenario on the kernel's
/// path, with no plant; since step B9 the kernel's plants run their
/// scripts in `lead-plants`, one process a part.
fn lead_scripts(args: &[String]) -> ExitCode {
    let Some(core) = path_dial(args, "lead-scripts") else { return ExitCode::from(2) };
    let Some((oname, opt)) = option(args, "lead-scripts") else { return ExitCode::from(2) };
    let Some(wo) = writes_only_dial(args, "lead-scripts", opt) else { return ExitCode::from(2) };
    quiet_hook();
    let (mut good, mut all) = (0, 0);
    let names: &[&str] = if wo { &SCRIPTS_WRITES_ONLY } else { &SCENARIOS };
    for &name in names {
        all += 1;
        match run_scenario(core, name, Plant::None, opt) {
            Ok(Ok(what)) => {
                good += 1;
                println!("scenario {name}: passes: {what}");
            }
            Ok(Err(why)) => println!("FAIL scenario {name}: {why}"),
            Err(msg) => println!("FAIL scenario {name}: {msg}"),
        }
        for row in PLANTS.iter().filter(|r| {
            core == Core::Model
                && Plant::BUILT.contains(&r.plant)
                && r.plant.applies(opt)
                && r.scenarios.contains(&name)
                && (!wo || Plant::STAGE_B.contains(&r.plant))
        }) {
            all += 1;
            match run_scenario(core, name, row.plant, opt) {
                Err(msg) => {
                    let m = monitor_of(&msg);
                    if row.monitors.contains(&m.as_str()) {
                        good += 1;
                        println!("scenario {name} with {}: caught by {m}", row.id);
                    } else {
                        println!("FAIL scenario {name} with {}: caught by {m}, outside its row: {msg}", row.id);
                    }
                }
                Ok(r) => println!("FAIL scenario {name} with {}: not caught ({r:?})", row.id),
            }
        }
    }
    if good == all {
        println!("ok lead scripts {oname}: {good} of {all}{}{}", reading(wo), on_path(core));
        ExitCode::SUCCESS
    } else {
        println!("FAILED lead scripts {oname}: {good} of {all}{}{}", reading(wo), on_path(core));
        ExitCode::from(1)
    }
}

/// Where a planted mistake was first caught on its configuration's seeds.
#[derive(Debug, Default)]
struct Catch {
    /// The first seed red with the plant and green without it, and what
    /// fired there.
    first: Option<(u64, String)>,
    /// Seeds red without the plant: skipped, never a catch (decision E13).
    skipped: Vec<u64>,
    /// Seeds run with the plant, less those skipped.
    tried: u64,
    /// For a plant counted only if reached: the seeds tried, green with
    /// the plant, that reached it (`Plant::reached`).
    reached: u64,
}

/// What a plant's run on its configuration showed.
#[derive(Debug, PartialEq, Eq)]
enum Shown {
    /// Caught at this seed, by this panic.
    Caught(u64, String),
    /// Not caught in the seeds tried; reached in this many of them, for a
    /// plant counted only if reached.
    Missed(u64),
    /// Counted only if reached, and no seed tried reached it: it counts
    /// neither way.
    NotReached,
}

/// How a plant's catch reads. A plant counted only if reached (the
/// kernel's design, 4.1; the writes-only reading's s10) that a seed
/// reached and no seed caught is missed, like any other.
fn shown(c: Catch, if_reached: bool) -> Shown {
    match c.first {
        Some((seed, msg)) => Shown::Caught(seed, msg),
        None if if_reached && c.reached == 0 => Shown::NotReached,
        None => Shown::Missed(c.reached),
    }
}

/// Runs seeds 1, 2, ... until one is red with the plant and green without
/// it, at most `max` seeds tried. `run(seed, planted)` runs one seed, with
/// the plant or without it, and gives the panic's text when it is red.
/// Decision E13: a catch counts only on a seed that is green without the
/// plant. A seed red with the plant and red without it is skipped, and the
/// next seed is tried; it does not count toward the seeds tried. The hunt
/// has an end (E13's dated line): it skips at most `max` seeds too, and
/// then ends with nothing caught. So a hunt that meets only red seeds runs
/// at most `max` of them, each twice.
fn first_catch(max: u64, mut run: impl FnMut(u64, bool) -> Result<(), String>) -> Catch {
    let mut c = Catch::default();
    let (mut seed, mut skipped) = (0, 0);
    while c.tried < max && skipped < max {
        seed += 1;
        let Err(msg) = run(seed, true) else {
            c.tried += 1;
            continue;
        };
        if run(seed, false).is_ok() {
            c.tried += 1;
            c.first = Some((seed, msg));
            break;
        }
        c.skipped.push(seed);
        skipped += 1;
    }
    c
}

/// `first_catch` on the model's world: `cfg`'s seeds under `opt`.
fn plant_catch(cfg: Config, opt: StreamOption, plant: Plant, max: u64) -> Catch {
    plant_catch_by::<ModelPath>(cfg, opt, plant, max, |t| plant.reached(t))
}

/// `plant_catch` on the path `P`, with `reach` telling from a seed's tally
/// how often the seed reached the plant (`Plant::reached` in a run), so a
/// test can count the reach of a plant that is never caught. The kernel's
/// plants count reach by their marker instead, so they give no `reach`.
fn plant_catch_by<P: Path + Plantable>(
    cfg: Config,
    opt: StreamOption,
    plant: Plant,
    max: u64,
    reach: impl Fn(&PathTally) -> Option<u64>,
) -> Catch {
    let world = |p: Plant| {
        let mut w = LeadWorld::<P>::new(cfg, opt);
        w.set_plant(p);
        Exec::new(w)
    };
    // A red seed leaves its world broken: the next seed starts a new one.
    let (mut planted, mut clean) = (world(plant), world(Plant::None));
    let mut reached = 0;
    let mut c = first_catch(max, |seed, with| {
        let e = if with { &mut planted } else { &mut clean };
        match catch_unwind(AssertUnwindSafe(|| run_lead_seed(e, seed))) {
            Ok(_) => {
                if with && reach(&e.world().tally()).is_some_and(|n| n > 0) {
                    reached += 1;
                }
                Ok(())
            }
            Err(p) => {
                *e = world(if with { plant } else { Plant::None });
                Err(panic_text(p.as_ref()))
            }
        }
    });
    c.reached = reached;
    c
}

/// The script the kernel's path cannot pass before slice 3 builds the free
/// list, and the line it fails with.
const FREE_LIST_SCRIPT: &str = "remove-add-write";
const FREE_LIST_FAIL: &str = "FAIL scenario remove-add-write: remove-add-write: the leader held the removed place back";

/// What is wrong with the lines of a `lead-scripts --path kernel` run with
/// calls, read as the kernel's record reads it (models/leader-path, "The
/// frame of the kernel's record with calls", (f)); none when it is exactly
/// the 20 of 21: each of the page's scripts but `remove-add-write` passes,
/// that one fails holding the removed place back, and the last line says
/// 20 of 21 on the kernel's path. Any other line is wrong too.
fn scripts_read(text: &str, oname: &str) -> Option<String> {
    let lines: Vec<&str> = text.lines().collect();
    let last = format!("FAILED lead scripts {oname}: 20 of 21, kernel path");
    if lines.last().copied() != Some(last.as_str()) {
        return Some(format!("its last line is not `{last}`: {}", lines.last().copied().unwrap_or("no line")));
    }
    let mut passed = Vec::new();
    let mut fails = 0;
    for l in &lines[..lines.len() - 1] {
        let pass = l.strip_prefix("scenario ").and_then(|r| r.split_once(": passes: ")).map(|(name, _)| name);
        match pass {
            Some(name) if passed.contains(&name) => return Some(format!("{name} passes twice")),
            Some(name) => passed.push(name),
            None if *l == FREE_LIST_FAIL => fails += 1,
            None => return Some(format!("a line that is not a pass and not {FREE_LIST_SCRIPT}'s: {l}")),
        }
    }
    let want: Vec<&str> = SCENARIOS.iter().copied().filter(|n| *n != FREE_LIST_SCRIPT).collect();
    if let Some(gone) = want.iter().find(|n| !passed.contains(n)) {
        return Some(format!("{gone} does not pass"));
    }
    if passed.len() != want.len() {
        return Some(format!("{} scripts pass, and the page has {}", passed.len(), want.len()));
    }
    if fails != 1 {
        return Some(format!("{FREE_LIST_SCRIPT} fails {fails} times, not once"));
    }
    None
}

/// `lead-scripts-read --option O <file>`: reads the lines of a
/// `lead-scripts --option O --path kernel` run with calls, kept in a file,
/// as the kernel's record reads them (`scripts_read`). That run ends
/// `FAILED ... 20 of 21, kernel path` with exit 1; this mode ends `ok lead
/// scripts-read ...` when the file is exactly that, and else `FAILED lead
/// scripts-read ...` with what it found, and exit 1.
fn lead_scripts_read(args: &[String]) -> ExitCode {
    let Some((oname, _)) = kernel_option(args, "lead-scripts-read") else { return ExitCode::from(2) };
    let mut files = Vec::new();
    let mut skip = false;
    for a in args.iter().skip(1) {
        if skip {
            skip = false;
        } else if a == "--option" {
            skip = true;
        } else if !a.starts_with("--") {
            files.push(a);
        }
    }
    let [file] = files[..] else {
        eprintln!("sim-run lead-scripts-read: it takes one file, the lines of a lead-scripts run");
        return ExitCode::from(2);
    };
    let Ok(text) = std::fs::read_to_string(file) else {
        eprintln!("sim-run lead-scripts-read: cannot read {file}");
        return ExitCode::from(2);
    };
    match scripts_read(&text, &oname) {
        None => {
            println!(
                "ok lead scripts-read {oname}: 20 of 21 pass, and {FREE_LIST_SCRIPT} fails for the free list alone, kernel path"
            );
            ExitCode::SUCCESS
        }
        Some(why) => {
            println!("FAILED lead scripts-read {oname}: {why}");
            ExitCode::from(1)
        }
    }
}

/// `lead-plants [--path P]`: the model's plants, or on the kernel's path
/// the kernel's (`kernel_plants`).
fn lead_plants(args: &[String]) -> ExitCode {
    match path_dial(args, "lead-plants") {
        Some(Core::Model) => model_plants(args),
        Some(Core::Kernel) => kernel_plants(args),
        None => ExitCode::from(2),
    }
}

/// `lead-plants --option O [--max N] [--only id,...] [--heal N]
/// [--writes-only]`: each built plant on its configuration from seed 1
/// until a seed is red with it and green without it, at most `max` seeds;
/// then its scripted scenarios. With `--writes-only`: the stage-B plants,
/// on their configurations writes-only, then their scenarios of that
/// reading; a plant counted only if reached (s10) that no seed tried
/// reached is `unproven`, and counts neither way, and one that a seed
/// reached and no seed caught fails.
fn model_plants(args: &[String]) -> ExitCode {
    let Some((oname, opt)) = option(args, "lead-plants") else { return ExitCode::from(2) };
    let max: u64 = flag(args, "--max").and_then(|m| m.parse().ok()).unwrap_or(200);
    let only: Vec<&str> = flag(args, "--only").map(|o| o.split(',').collect()).unwrap_or_default();
    let Some(heal) = heal_dial(args, "lead-plants") else { return ExitCode::from(2) };
    let Some(wo) = writes_only_dial(args, "lead-plants", opt) else { return ExitCode::from(2) };
    let left = plants_left_out(&only, wo, opt);
    if !left.is_empty() {
        let what = if wo { "the stage-B plants" } else { "the built plants that apply" };
        eprintln!("sim-run lead-plants: --only names no plant this run holds: {}; it runs {what}", left.join(", "));
        return ExitCode::from(2);
    }
    quiet_hook();
    let (mut seen, mut all, mut unproven) = (0, 0, 0);
    for row in PLANTS.iter().filter(|r| runs_plant(r.plant, wo, opt)) {
        if !only.is_empty() && !only.contains(&row.id) {
            continue;
        }
        all += 1;
        let mut line = format!("{} {}", row.id, row.breaks);
        let mut good = true;
        if !row.config.is_empty() {
            let Some(cfg) = config_healed(row.config, heal, wo) else {
                println!("FAIL plant {}: its configuration {} is not built", row.id, row.config);
                continue;
            };
            let c = plant_catch(cfg, opt, row.plant, max);
            let skipped = c.skipped.clone();
            let tried = c.tried;
            match shown(c, wo && Plant::IF_REACHED.contains(&row.plant)) {
                Shown::NotReached => {
                    // Counted only if reached, and no seed tried reached
                    // it: it counts neither way.
                    all -= 1;
                    unproven += 1;
                    println!(
                        "unproven {line}: not reached in {tried} seeds of {}, writes-only; counted only if reached",
                        row.config
                    );
                    continue;
                }
                Shown::Missed(0) => {
                    good = false;
                    line.push_str(&format!(": NOT caught in {max} seeds of {}", row.config));
                }
                Shown::Missed(n) => {
                    good = false;
                    line.push_str(&format!(
                        ": NOT caught in {max} seeds of {}, though {n} of them reached it",
                        row.config
                    ));
                }
                Shown::Caught(seed, msg) => {
                    let m = monitor_of(&msg);
                    let inside = row.monitors.contains(&m.as_str());
                    good &= inside;
                    line.push_str(&format!(" caught by {m} at seed {seed} of {}", row.config));
                    if !inside {
                        line.push_str(&format!(", OUTSIDE its row: {msg}"));
                    }
                }
            }
            if !skipped.is_empty() {
                let s: Vec<String> = skipped.iter().map(u64::to_string).collect();
                line.push_str(&format!(" (skipped, red without the plant: seed {})", s.join(", ")));
            }
        }
        for name in row.scenarios.iter().filter(|n| SCENARIOS.contains(n) && (!wo || SCRIPTS_WRITES_ONLY.contains(n))) {
            match run_scenario(Core::Model, name, row.plant, opt) {
                Err(msg) => {
                    let m = monitor_of(&msg);
                    let inside = row.monitors.contains(&m.as_str());
                    good &= inside;
                    line.push_str(&format!("; scenario {name}: caught by {m}"));
                    if !inside {
                        line.push_str(&format!(", OUTSIDE its row: {msg}"));
                    }
                }
                Ok(r) => {
                    good = false;
                    line.push_str(&format!("; scenario {name}: NOT caught ({r:?})"));
                }
            }
        }
        if good {
            seen += 1;
            println!("caught {line}");
        } else {
            println!("FAIL plant {line}");
        }
    }
    let mut dial = if heal == Config::BASE.heal_ticks { String::new() } else { format!(", heal {heal}") };
    if unproven > 0 {
        dial.push_str(&format!(", {unproven} unproven: not reached"));
    }
    dial.push_str(reading(wo));
    if seen == all {
        println!("ok lead plants {oname}: {seen} of {all} planted mistakes seen{dial}");
        ExitCode::SUCCESS
    } else {
        println!("FAILED lead plants {oname}: {seen} of {all} planted mistakes seen{dial}");
        ExitCode::from(1)
    }
}

/// Whether `lead-plants` runs a plant's row under `opt`: a built plant
/// that applies to it, and with `--writes-only` a stage-B one.
fn runs_plant(plant: Plant, wo: bool, opt: StreamOption) -> bool {
    Plant::BUILT.contains(&plant) && plant.applies(opt) && (!wo || Plant::STAGE_B.contains(&plant))
}

/// The `--only` ids that name no plant this run holds.
fn plants_left_out<'a>(only: &[&'a str], wo: bool, opt: StreamOption) -> Vec<&'a str> {
    only.iter().copied().filter(|id| !PLANTS.iter().any(|r| r.id == *id && runs_plant(r.plant, wo, opt))).collect()
}

/// What catches a kernel plant's part: a monitor of its row, a kernel fault
/// naming an id its row names, or its row's coverage minimum.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum By {
    Monitor,
    Fault,
    Minimum,
}

impl By {
    /// The word a part's line gives it.
    fn word(self) -> &'static str {
        match self {
            By::Monitor => "monitor",
            By::Fault => "fault",
            By::Minimum => "minimum",
        }
    }

    fn of_word(w: &str) -> Option<By> {
        [By::Monitor, By::Fault, By::Minimum].into_iter().find(|b| b.word() == w)
    }
}

/// What a panic shows for a kernel plant's row: caught by a monitor of the
/// row, or by a kernel fault whose panic starts with an id the row names
/// and `: `; else nothing the row names.
fn catch_of(row: &KernelPlantRow, msg: &str) -> Option<By> {
    if row.monitors.contains(&monitor_of(msg).as_str()) {
        return Some(By::Monitor);
    }
    let names = |f: &&str| msg.strip_prefix(*f).is_some_and(|rest| rest.starts_with(": "));
    row.faults.iter().any(names).then_some(By::Fault)
}

/// How a caught panic reads on a part's line.
fn caught_by(by: By, msg: &str) -> String {
    match by {
        By::Fault => format!("a kernel fault naming {}", msg.split(": ").next().unwrap_or("")),
        By::Monitor | By::Minimum => monitor_of(msg),
    }
}

/// The seeds a part skipped, red with every rule on (decision E13).
fn skipped_words(skipped: &[u64]) -> String {
    if skipped.is_empty() {
        return String::new();
    }
    let s: Vec<String> = skipped.iter().map(u64::to_string).collect();
    format!(" (skipped, red with every rule on: seed {})", s.join(", "))
}

/// A part's line for a panic: `caught <by> <how>`, or `missed` with what
/// fired outside its row.
fn panic_part(row: &KernelPlantRow, msg: &str, at: &str) -> String {
    match catch_of(row, msg) {
        Some(by) => format!("caught {} by {}{at}", by.word(), caught_by(by, msg)),
        None => format!("missed caught by {}{at}, outside its row: {msg}", monitor_of(msg)),
    }
}

/// A configuration's part of a kernel plant's row: seeds from 1 until one
/// is red with the id off and green with every rule on, at most `max`
/// tried (E13).
fn seeds_part(row: &KernelPlantRow, cfg: Config, opt: StreamOption, max: u64) -> String {
    let c = plant_catch_by::<KernelPath>(cfg, opt, row.plant(), max, |_| None);
    let skipped = skipped_words(&c.skipped);
    match c.first {
        Some((seed, msg)) => format!("{}{skipped}", panic_part(row, &msg, &format!(" at seed {seed}"))),
        None => format!("missed not caught in {} seeds{skipped}", c.tried),
    }
}

/// A seed's run on the kernel's path: the minimum's counter for it, or the
/// panic's text. A red seed leaves its world broken, so the next seed
/// starts a new one.
fn minimum_seed(
    e: &mut Exec<LeadWorld<KernelPath>>,
    new: impl Fn() -> Exec<LeadWorld<KernelPath>>,
    id: &str,
    seed: u64,
) -> Result<u64, String> {
    match catch_unwind(AssertUnwindSafe(|| run_lead_seed(e, seed))) {
        Ok(_) => Ok(cover_value(id, &e.world().counters, &e.world().tally()).unwrap_or(0)),
        Err(p) => {
            *e = new();
            Err(panic_text(p.as_ref()))
        }
    }
}

/// The floor of a minimum read on `tried` seeds: the page's number, for
/// 1,000 seeds, scaled to them.
fn floor_of(min: u64, tried: u64) -> u64 {
    min * tried / 1000
}

/// A configuration's part of a row read by a coverage minimum
/// (`row-store.2`'s `from-parts`): every seed tried runs with the id off
/// and with every rule on. Caught when no seed is red with the id off, the
/// counter over the seeds tried is under the floor with the id off, and
/// at or over it with every rule on. A seed red with the id off and green
/// with every rule on stops the part, as any catch does (E13).
fn minimum_part(row: &KernelPlantRow, id: &str, cfg: Config, opt: StreamOption, max: u64) -> String {
    let Some(m) = MINIMA.iter().find(|m| m.id == id) else {
        return format!("missed the minimum {id} is not one of the page's");
    };
    let new = |p: Plant| {
        move || {
            let mut w = LeadWorld::<KernelPath>::new(cfg, opt);
            w.set_plant(p);
            Exec::new(w)
        }
    };
    let (off, on) = (new(row.plant()), new(Plant::None));
    let (mut planted, mut clean) = (off(), on());
    let (mut tried, mut skipped, mut sum_off, mut sum_on) = (0, Vec::new(), 0, 0);
    let mut seed = 0;
    while tried < max {
        seed += 1;
        match (minimum_seed(&mut planted, off, id, seed), minimum_seed(&mut clean, on, id, seed)) {
            (Err(msg), Ok(_)) => {
                let at = format!(" at seed {seed}{}", skipped_words(&skipped));
                return panic_part(row, &msg, &at);
            }
            (Err(_), Err(_)) => skipped.push(seed),
            (Ok(_), Err(msg)) => {
                return format!("missed seed {seed} is red with every rule on and green with the id off: {msg}");
            }
            (Ok(a), Ok(b)) => {
                tried += 1;
                sum_off += a;
                sum_on += b;
            }
        }
    }
    let floor = floor_of(m.min, tried);
    let what = format!(
        "{id} {sum_off} with the id off and {sum_on} with every rule on, the floor {floor} over {tried} seeds{}",
        skipped_words(&skipped)
    );
    if sum_off < floor && sum_on >= floor {
        format!("caught {} by the minimum: {what}", By::Minimum.word())
    } else {
        format!("missed by the minimum: {what}")
    }
}

/// A script's part of a kernel plant's row: the script once, with the id
/// off.
fn script_part(row: &KernelPlantRow, name: &str, opt: StreamOption) -> String {
    match run_scenario(Core::Kernel, name, row.plant(), opt) {
        Err(msg) => panic_part(row, &msg, ""),
        Ok(Ok(what)) => format!("missed passes: {what}"),
        Ok(Err(why)) => format!("missed does not reach its point: {why}"),
    }
}

/// The option of a run on the kernel's path that reads the page's record:
/// `kag-c0`, the one the kernel builds, or its control `ka-c0`. None,
/// after a word on stderr, for any other.
fn kernel_option(args: &[String], mode: &str) -> Option<(String, StreamOption)> {
    let (oname, opt) = option(args, mode)?;
    if opt != KERNEL_BUILT && opt != StreamOption::CONTROL {
        eprintln!("sim-run {mode}: the kernel's path runs kag-c0 and its control ka-c0, not {oname}");
        return None;
    }
    Some((oname, opt))
}

/// The dials of a run of the kernel's plants.
struct KernelDials {
    oname: String,
    opt: StreamOption,
    /// The writes-only reading: stage B's rows. Else the rows with calls.
    wo: bool,
    max: u64,
    heal: u32,
}

/// The dials a kernel plant's run takes: the option, `kag-c0` or with
/// calls its control; `--writes-only`, which picks stage B's rows over
/// the rows with calls; `--max` and `--heal`. None, after a word on
/// stderr, when one is wrong.
fn kernel_dials(args: &[String], mode: &str) -> Option<KernelDials> {
    let (oname, opt) = kernel_option(args, mode)?;
    let wo = writes_only_dial(args, mode, opt)?;
    let max = match flag(args, "--max").map(str::parse::<u64>) {
        None => 200,
        Some(Ok(n)) if n > 0 => n,
        Some(_) => {
            eprintln!("sim-run {mode}: --max is a number of seeds above 0");
            return None;
        }
    };
    let heal = heal_dial(args, mode)?;
    Some(KernelDials { oname, opt, wo, max, heal })
}

/// `kernel-plant <id> <part> --option kag-c0 [--writes-only] [--max N]
/// [--heal N]`: one part of a kernel plant's row, a configuration's seeds
/// or a script, with the id off: a row of stage B's with `--writes-only`,
/// else a row with calls. `lead-plants --path kernel` runs each
/// part in a process of its own, with `RULE_HIT_FILE` naming a fresh file,
/// which the `rule` crate makes when the id's marker is first reached with
/// the id off. Its last line is `part caught <by> ...` (exit 0) or `part
/// missed ...` (exit 1); whether the marker was reached is the parent's to
/// read. The control `ka-c0` takes no kernel plant, so it is refused.
fn kernel_plant(args: &[String]) -> ExitCode {
    let (Some(id), Some(part)) = (args.get(1), args.get(2)) else {
        eprintln!("sim-run kernel-plant: it takes a rule id and a part, a configuration or a script");
        return ExitCode::from(2);
    };
    let Some(KernelDials { opt, wo, max, heal, .. }) = kernel_dials(args, "kernel-plant") else {
        return ExitCode::from(2);
    };
    if opt == StreamOption::CONTROL {
        eprintln!("sim-run kernel-plant: the control ka-c0 takes no kernel plant: its one switch is in use");
        return ExitCode::from(2);
    }
    let Some(row) = KernelPlantRow::named_in(wo, id) else {
        eprintln!("sim-run kernel-plant: {id} is not one of the kernel's plants{}", reading(wo));
        return ExitCode::from(2);
    };
    let line = if row.configs.contains(&part.as_str()) {
        let Some(cfg) = config_healed(part, heal, wo) else {
            eprintln!("sim-run kernel-plant: no configuration {part} is built");
            return ExitCode::from(2);
        };
        // A seed's panic is read on the part's line, not by the hook.
        quiet_hook();
        match row.minimum {
            Some(m) => minimum_part(row, m, cfg, opt, max),
            None => seeds_part(row, cfg, opt, max),
        }
    } else if row.scripts.contains(&part.as_str()) {
        quiet_hook();
        script_part(row, part, opt)
    } else {
        eprintln!("sim-run kernel-plant: {part} is not a part of {id}'s row");
        return ExitCode::from(2);
    };
    println!("part {line}");
    if line.starts_with("caught ") {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}

/// What a kernel plant's part showed: its process's line, read with
/// whether that process reached the id's marker.
#[derive(Debug, PartialEq, Eq)]
enum Part {
    /// Caught by what its row names, in a process that reached the marker.
    Caught(By, String),
    /// Reached, and not caught by what its row names: a miss.
    Missed(String),
    /// Its process never reached the marker.
    NotReached(String),
    /// The hit proof fails: caught in a process that never reached the
    /// marker, or a process that gave no part's line.
    Broken(String),
}

/// A part's showing, from its process's standard output and exit code
/// and whether the hit file was made.
fn part_shown(out: &str, code: Option<i32>, hit: bool) -> Part {
    let Some(line) = out.lines().rev().find_map(|l| l.strip_prefix("part ")) else {
        return Part::Broken(format!("its process gave no part's line (exit {code:?})"));
    };
    if let Some(rest) = line.strip_prefix("caught ") {
        let (word, text) = rest.split_once(' ').unwrap_or((rest, ""));
        return match (By::of_word(word), code, hit) {
            (Some(by), Some(0), true) => Part::Caught(by, text.to_string()),
            (Some(_), Some(0), false) => Part::Broken(format!("{text}, but its process never reached the marker")),
            _ => Part::Broken(format!("its process's line does not read: {line} (exit {code:?})")),
        };
    }
    match (line.strip_prefix("missed "), code, hit) {
        (Some(text), Some(1), true) => Part::Missed(text.to_string()),
        (Some(text), Some(1), false) => Part::NotReached(text.to_string()),
        _ => Part::Broken(format!("its process's line does not read: {line} (exit {code:?})")),
    }
}

/// How a part reads on its row's line.
fn part_words(name: &str, p: &Part) -> String {
    match p {
        Part::Caught(_, t) => format!("{name}: {t}"),
        Part::Missed(t) => format!("{name}: reached, {t}"),
        Part::NotReached(t) => format!("{name}: not reached, {t}"),
        Part::Broken(t) => format!("{name}: the hit proof FAILS: {t}"),
    }
}

/// What a kernel plant's row showed, from its parts.
#[derive(Debug, PartialEq, Eq)]
enum RowShown {
    /// Every part caught; `by_monitor` when a monitor caught every one.
    Caught { by_monitor: bool },
    /// A part not caught, or its hit proof failing.
    Missed,
    /// Counted only if reached, and no part reached: neither way.
    Unproven,
}

/// A row is caught when every part is, and counted only if reached it is
/// unproven when no part reached its marker.
fn row_shown(parts: &[Part], if_reached: bool) -> RowShown {
    if !parts.is_empty() && parts.iter().all(|p| matches!(p, Part::Caught(..))) {
        let by_monitor = parts.iter().all(|p| matches!(p, Part::Caught(By::Monitor, _)));
        return RowShown::Caught { by_monitor };
    }
    if if_reached && !parts.is_empty() && parts.iter().all(|p| matches!(p, Part::NotReached(_))) {
        return RowShown::Unproven;
    }
    RowShown::Missed
}

/// T4's line (the kernel's design, 4.2 and 5.3): the ids caught of the
/// `all` switchable ones a run reads, against 85 % of them, rounded up.
fn t4_line(caught: usize, by_monitor: usize, all: usize) -> String {
    let bar = t4_bar(all);
    let met = if caught >= bar { "met" } else { "NOT met" };
    format!(
        "T4: {caught} of {all} switchable ids caught, {by_monitor} of them by a monitor in every part; the bar is {bar}: {met}"
    )
}

/// T4's bar: 85 % of the switchable ids, rounded up (the kernel's design,
/// 4.2): 24 of 28 at stage B's merge, 25 of 29 since `shape-rule.3` joined
/// at B11c's fixes, 26 of 30 since `shape-rule.2` joined at SR2b, and 29
/// of the 34 rows with calls.
const fn t4_bar(all: usize) -> usize {
    (all * 85).div_ceil(100)
}

// The two tables' bars, as the pages write them.
const _: () = assert!(t4_bar(KERNEL_PLANTS.len()) == 26 && t4_bar(KERNEL_PLANTS_CALLS.len()) == 29);

/// Runs one part of a kernel plant's row in a process of its own, with
/// `RULE_HIT_FILE` naming a fresh file, and reads it.
fn run_part(id: &str, part: &str, dials: &[String]) -> Part {
    let hit = std::env::temp_dir().join(format!("sim-run-hit-{}-{id}-{part}", std::process::id()));
    let _ = std::fs::remove_file(&hit);
    let out = std::env::current_exe().and_then(|exe| {
        Command::new(exe)
            .args(["kernel-plant", id, part])
            .args(dials)
            .env("RULE_HIT_FILE", &hit)
            .env_remove("RULE_OFF")
            .stderr(Stdio::inherit())
            .output()
    });
    let reached = hit.exists();
    let _ = std::fs::remove_file(&hit);
    match out {
        Ok(o) => part_shown(&String::from_utf8_lossy(&o.stdout), o.status.code(), reached),
        Err(e) => Part::Broken(format!("its process did not run: {e}")),
    }
}

/// One of the client's or the world's plants on the kernel's path, with
/// every rule on (`KERNEL_WORLD_PLANTS`; the kernel's design, 4.2), read
/// by its own row on the page as `lead-plants` reads a plant on the
/// model's path: its configuration's seeds, with calls, from seed 1 until
/// one is red with it and green without it, at most `max` tried (E13),
/// then its scripts. Its line, and whether a monitor of its row caught it
/// in each.
fn world_plant(row: &PlantRow, opt: StreamOption, max: u64, heal: u32) -> (bool, String) {
    let mut line = format!("{} {}", row.id, row.breaks);
    let mut good = true;
    let inside = |msg: &str, line: &mut String| {
        let m = monitor_of(msg);
        let inside = row.monitors.contains(&m.as_str());
        if !inside {
            line.push_str(&format!(", OUTSIDE its row: {msg}"));
        }
        inside
    };
    if !row.config.is_empty() {
        let Some(cfg) = config_healed(row.config, heal, false) else {
            return (false, format!("{line}: its configuration {} is not built", row.config));
        };
        let (c, kernels) = held_to_the_kernel(Core::Kernel, door_steps, || {
            plant_catch_by::<KernelPath>(cfg, opt, row.plant, max, |_| None)
        });
        if !kernels {
            return (false, format!("{line}: {NOT_THE_KERNELS}"));
        }
        match &c.first {
            Some((seed, msg)) => {
                line.push_str(&format!(" caught by {} at seed {seed} of {}", monitor_of(msg), row.config));
                good &= inside(msg, &mut line);
            }
            None => {
                good = false;
                line.push_str(&format!(": NOT caught in {} seeds of {}", c.tried, row.config));
            }
        }
        if !c.skipped.is_empty() {
            let s: Vec<String> = c.skipped.iter().map(u64::to_string).collect();
            line.push_str(&format!(" (skipped, red without the plant: seed {})", s.join(", ")));
        }
    }
    for name in row.scenarios.iter().filter(|n| SCENARIOS.contains(n)) {
        let (ran, kernels) =
            held_to_the_kernel(Core::Kernel, door_steps, || run_scenario(Core::Kernel, name, row.plant, opt));
        if !kernels {
            return (false, format!("{line}; scenario {name}: {NOT_THE_KERNELS}"));
        }
        match ran {
            Err(msg) => {
                line.push_str(&format!("; scenario {name}: caught by {}", monitor_of(&msg)));
                good &= inside(&msg, &mut line);
            }
            Ok(r) => {
                good = false;
                line.push_str(&format!("; scenario {name}: NOT caught ({r:?})"));
            }
        }
    }
    (good, line)
}

/// The page's plants a run of the kernel's rows caught, of those the rows
/// carry: a plant is caught when every row that carries it is (X5 sits on
/// two). `caught` names the rows caught, by id.
fn page_plants_caught(rows: &[&KernelPlantRow], caught: &[&str]) -> (usize, usize) {
    let mut plants: Vec<&str> = rows.iter().flat_map(|r| r.plants.iter().copied()).collect();
    plants.sort_unstable();
    plants.dedup();
    let on = |p: &&&str| rows.iter().filter(|r| r.plants.contains(*p)).all(|r| caught.contains(&r.id));
    (plants.iter().filter(on).count(), plants.len())
}

/// `lead-plants --path kernel --option kag-c0 [--writes-only] [--max N]
/// [--only id,...] [--heal N]`: each row of the kernel's plants, stage
/// B's `KERNEL_PLANTS` with `--writes-only` and else the rows with calls,
/// `KERNEL_PLANTS_CALLS` (the kernel's design, 4.1, 4.2 and B9), each of
/// its parts in a process of its own (`run_part`), then T4. With calls,
/// then the client's and the world's plants that apply
/// (`KERNEL_WORLD_PLANTS`), each in this process with every rule on
/// (`world_plant`), and the count of the page's plants caught. Under the
/// control `ka-c0`: no kernel plant, and those of the three that apply.
/// `--only` names rule ids, and with calls those plants' ids.
fn kernel_plants(args: &[String]) -> ExitCode {
    let Some(KernelDials { oname, opt, wo, max, heal }) = kernel_dials(args, "lead-plants") else {
        return ExitCode::from(2);
    };
    let control = opt == StreamOption::CONTROL;
    let table: &[KernelPlantRow] = if control { &[] } else { KernelPlantRow::table(wo) };
    let world: Vec<&PlantRow> =
        PLANTS.iter().filter(|r| !wo && KERNEL_WORLD_PLANTS.contains(&r.plant) && r.plant.applies(opt)).collect();
    let only: Vec<&str> = flag(args, "--only").map(|o| o.split(',').collect()).unwrap_or_default();
    let named = |id: &&str| table.iter().any(|r| r.id == *id) || world.iter().any(|r| r.id == *id);
    let left: Vec<&str> = only.iter().copied().filter(|id| !named(id)).collect();
    if !left.is_empty() {
        eprintln!(
            "sim-run lead-plants: --only names no kernel plant: {}; on the kernel's path it takes rule ids of the rows this run reads, and with calls s01, s02 and s13 where they apply",
            left.join(", ")
        );
        return ExitCode::from(2);
    }
    let (max_s, heal_s) = (max.to_string(), heal.to_string());
    let mut dials: Vec<String> =
        ["--option", &oname, "--max", &max_s, "--heal", &heal_s].iter().map(|w| (*w).to_string()).collect();
    if wo {
        dials.push("--writes-only".to_string());
    }
    let rows: Vec<&KernelPlantRow> = table.iter().filter(|r| only.is_empty() || only.contains(&r.id)).collect();
    let (mut caught, mut all, mut unproven, mut by_monitor, mut paged) = (0, 0, 0, 0, 0);
    let mut caught_ids = Vec::new();
    for row in &rows {
        let names: Vec<&str> = row.configs.iter().chain(row.scripts.iter()).copied().collect();
        let parts: Vec<Part> = names.iter().map(|n| run_part(row.id, n, &dials)).collect();
        let words: Vec<String> = names.iter().zip(&parts).map(|(n, p)| part_words(n, p)).collect();
        let plants = if row.plants.is_empty() { String::new() } else { format!(" ({})", row.plants.join(", ")) };
        let line = format!("{}{plants}: {}", row.id, words.join("; "));
        match row_shown(&parts, row.if_reached) {
            RowShown::Caught { by_monitor: m } => {
                all += 1;
                caught += 1;
                by_monitor += usize::from(m);
                paged += usize::from(!row.plants.is_empty());
                caught_ids.push(row.id);
                println!("caught {line}");
            }
            RowShown::Missed => {
                all += 1;
                println!("missed {line}");
            }
            RowShown::Unproven => {
                unproven += 1;
                println!("unproven {line}; counted only if reached");
            }
        }
    }
    // The client's and the world's plants, with every rule on, in this
    // process: a seed's panic is read on the plant's line, not by the hook.
    quiet_hook();
    let (mut world_caught, mut world_all) = (0, 0);
    for row in world.iter().filter(|r| only.is_empty() || only.contains(&r.id)) {
        world_all += 1;
        let (good, line) = world_plant(row, opt, max, heal);
        if good {
            world_caught += 1;
            println!("caught {line}");
        } else {
            println!("FAIL plant {line}");
        }
    }
    if only.is_empty() && !control {
        if wo {
            let with = table.iter().filter(|r| !r.plants.is_empty()).count();
            println!("stage B: {paged} of {with} ids with page plants caught");
        } else {
            let (on, of) = page_plants_caught(&rows, &caught_ids);
            println!(
                "the page's plants: {} of {} caught: {on} of {of} on kernel switches, {world_caught} of {world_all} of the client's and the world's",
                on + world_caught,
                of + world_all
            );
        }
        println!("{}", t4_line(caught, by_monitor, table.len()));
    }
    let mut tail = String::new();
    if unproven > 0 {
        tail.push_str(&format!(", {unproven} unproven: not reached"));
    }
    let good = caught == all && world_caught == world_all;
    let word = if good { "ok" } else { "FAILED" };
    let theirs = format!("{world_caught} of {world_all} of the client's and the world's plants caught");
    if control {
        println!("{word} lead plants {oname}: {theirs}, no kernel plant under the control, kernel path");
    } else if wo {
        println!("{word} lead plants {oname}: {caught} of {all} rule ids caught{tail}, writes-only, kernel path");
    } else {
        println!("{word} lead plants {oname}: {caught} of {all} rule ids caught{tail}, {theirs}, kernel path");
    }
    if good {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}

/// `lead-path --option O [--path P]`: the `call-behind` path's counts for
/// one option. On the kernel's path (since step D4) the option is
/// `kag-c0` or its control, and the last line says so.
fn lead_path(args: &[String]) -> ExitCode {
    let Some(core) = path_dial(args, "lead-path") else { return ExitCode::from(2) };
    let named = match core {
        Core::Model => option(args, "lead-path"),
        Core::Kernel => kernel_option(args, "lead-path"),
    };
    let Some((oname, opt)) = named else { return ExitCode::from(2) };
    if args.iter().any(|a| a == "--writes-only") {
        eprintln!("sim-run lead-path: --writes-only has no form here: the cost behind a call is read with calls");
        return ExitCode::from(2);
    }
    quiet_hook();
    let run = || match core {
        Core::Model => call_behind::<ModelPath>(opt),
        Core::Kernel => call_behind::<KernelPath>(opt),
    };
    let (ran, kernels) = held_to_the_kernel(core, door_steps, || catch_unwind(AssertUnwindSafe(run)));
    if !kernels {
        println!("FAIL lead path {oname}: {NOT_THE_KERNELS}");
        return ExitCode::from(1);
    }
    match ran {
        Ok(Ok(b)) => {
            println!("path {oname} {}", b.line());
            println!("ok lead path{}", on_path(core));
            ExitCode::SUCCESS
        }
        Ok(Err(why)) => {
            println!("FAIL lead path {oname}: {why}");
            ExitCode::from(1)
        }
        Err(p) => {
            println!("FAIL lead path {oname}: {}", panic_text(p.as_ref()));
            ExitCode::from(1)
        }
    }
}

/// One event table's run: `Ok` when it is green, else what went wrong or
/// the text of its panic.
fn table_run(t: &Table, off: Option<&str>) -> Result<(), String> {
    match catch_unwind(AssertUnwindSafe(|| sim::kernel_events::run(t, off))) {
        Ok(r) => r,
        Err(p) => Err(panic_text(p.as_ref())),
    }
}

/// What `lead-dial` saw for option `oname`: of `seeds` seeds, those whose
/// two runs gave lines apart (`differ`) and those red with the dial on
/// (`red`).
fn dial_verdict(oname: &str, seeds: u64, differ: u64, red: u64) -> (bool, String) {
    match (differ, red) {
        (0, 0) if seeds > 0 => (true, format!("ok lead dial {oname}: {seeds} seeds, 0 differ")),
        (_, 0) => (false, format!("FAIL lead dial {oname}: {seeds} seeds, {differ} differ")),
        _ => (false, format!("FAIL lead dial {oname}: {seeds} seeds, {differ} differ, {red} red with the dial on")),
    }
}

/// `lead-dial --option <O> [--from S] [--count N] [--configs a,b]`: the
/// table dial's check, on the model's path. Each seed of each configuration
/// runs with the dial on, as every other mode runs it, then with the dial
/// off; the two runs must give the same events and the same trace hash.
fn lead_dial(args: &[String]) -> ExitCode {
    let Some((oname, opt)) = option(args, "lead-dial") else { return ExitCode::from(2) };
    if args.iter().any(|a| a == "--path" || a == "--writes-only") {
        eprintln!(
            "sim-run lead-dial: the dial is the model's and matters only with calls; no --path, no --writes-only"
        );
        return ExitCode::from(2);
    }
    let num = |name: &str, d: u64| flag(args, name).and_then(|v| v.parse::<u64>().ok()).unwrap_or(d);
    let (from, count) = (num("--from", 1), num("--count", 100));
    let names: Vec<&str> = flag(args, "--configs").map_or_else(|| Config::ALL.to_vec(), |c| c.split(',').collect());
    // A monitor's panic is reported on the seed's line, not by the hook.
    quiet_hook();
    let (mut total, mut differ, mut red) = (0u64, 0u64, 0u64);
    for name in names {
        let Some(on) = Config::named(name) else {
            eprintln!("sim-run lead-dial: no configuration {name} is built");
            return ExitCode::from(2);
        };
        let cfgs = [on, Config { call_table: false, ..on }];
        let new = |cfg: Config| Exec::new(LeadWorld::<ModelPath>::new(cfg, opt));
        let mut execs = cfgs.map(new);
        let (mut ran, mut apart, mut digest) = (0u64, 0u64, 0u64);
        for seed in from..from + count {
            // The seed's line, or its panic's text, with the dial on and off.
            let lines = [0, 1].map(|i| match catch_unwind(AssertUnwindSafe(|| run_lead_seed(&mut execs[i], seed))) {
                Ok(o) => Ok((o.events, o.hash)),
                Err(p) => {
                    execs[i] = new(cfgs[i]);
                    Err(panic_text(p.as_ref()))
                }
            });
            ran += 1;
            let said = |l: &Result<(u64, u64), String>| match l {
                Ok((events, hash)) => format!("{events} {hash:016x}"),
                Err(why) => format!("red: {why}"),
            };
            match &lines[0] {
                Ok((events, hash)) => digest = digest.wrapping_add(mix(seed ^ hash.rotate_left(17) ^ (events << 40))),
                Err(_) => red += 1,
            }
            if lines[0] != lines[1] || lines[0].is_err() {
                apart += u64::from(lines[0] != lines[1]);
                println!("differs {name} {oname} seed {seed}: on {}, off {}", said(&lines[0]), said(&lines[1]));
            }
        }
        println!("dial {name} {oname}: {ran} seeds, {apart} differ, digest {digest:016x}");
        total += ran;
        differ += apart;
    }
    let (good, last) = dial_verdict(&oname, total, differ, red);
    println!("{last}");
    if good {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}

/// What `kernel-events` saw: of `all` tables, those `green` with every rule
/// on, and of them those red with the rule `off` (`bit`).
fn events_verdict(off: Option<&str>, all: usize, green: usize, bit: usize) -> (bool, String) {
    let red = all - green;
    match off {
        None if red == 0 => (true, format!("ok kernel-events: {green} of {all} tables green")),
        None => (false, format!("FAIL kernel-events: {green} of {all} tables green, {red} red")),
        Some(id) if red > 0 => {
            (false, format!("FAIL kernel-events --off {id}: {red} of {all} tables red with every rule on"))
        }
        Some(id) if bit > 0 => (true, format!("ok kernel-events --off {id}: it bites: {bit} of {all} tables red")),
        Some(id) => (false, format!("FAIL kernel-events --off {id}: no table goes red, of {all}")),
    }
}

/// `kernel-events [--off <id>]`: each event table with every rule on, one
/// line each. With `--off <id>`, each table green with every rule on runs
/// again with `id` switched off.
fn kernel_events(args: &[String]) -> ExitCode {
    let given = args.iter().any(|a| a == "--off");
    let off = flag(args, "--off").filter(|id| !id.starts_with("--"));
    if given && off.is_none() {
        eprintln!("sim-run kernel-events: --off names one rule id");
        return ExitCode::from(2);
    }
    // A table's panic is reported on its line, not by the hook.
    quiet_hook();
    let (mut green, mut bit) = (0, 0);
    for t in &TABLES {
        let what = match (table_run(t, None), off) {
            (Err(why), _) => format!("red with every rule on: {why}"),
            (Ok(()), None) => {
                green += 1;
                "green".to_string()
            }
            (Ok(()), Some(id)) => {
                green += 1;
                match table_run(t, Some(id)) {
                    Ok(()) => format!("green, and green with {id} off"),
                    Err(why) => {
                        bit += 1;
                        format!("green, and red with {id} off: {why}")
                    }
                }
            }
        };
        println!("table {} ({}): {what}", t.name, t.event);
    }
    let (good, last) = events_verdict(off, TABLES.len(), green, bit);
    println!("{last}");
    if good {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}

fn line(seed: u64, o: Outcome) {
    println!("{seed} {} {:016x}", o.events, o.hash);
}

/// `full <config> <start> <count> [--plant <id>] [--readers] [--every
/// <n|off>] [--threads one|group|shared2|shared3|shared4]`: seeds of the full-stack world
/// (server/DESIGN.md 2.1, as built at S4a) under the Rust driver.
/// `--threads` is how a server's groups sit on its kernel threads, `group`
/// unless given (spec/SHELL.md 2.15, as built at HT3); `one` is one Node a
/// server, whose lines are those before HT3. `--every` is the tapes' digest spacing,
/// 1 unless given, `off` for tapes that record nothing (spec/RECORDER.md
/// 5.1, as built at R4); since R5 the seed lines move with it, as they fold
/// the tapes (2.7).
/// One seed line each, `<config> <seed> <events> <hash> heal <n>` and the
/// chaos drawn, then [`full_ok`]'s line; a red seed stops the run
/// with [`full_red`]'s line, which names the tick it reached. On its error
/// stream: the sums, and the Rust half's share of the drain (7.1 risk 1),
/// provisional on any box but the quiet machine: outside steps and Node
/// steps a seed, and native time a seed.
fn full(args: &[String]) -> ExitCode {
    let num = |i: usize| args.get(i).and_then(|s| s.parse::<u64>().ok());
    let (Some(name), Some(start), Some(count)) = (args.get(1), num(2), num(3)) else {
        eprintln!("usage: sim-run full <config> <start> <count> [--plant <id>] [--readers] [--every <n|off>] [--threads one|group|shared2|shared3|shared4]");
        return ExitCode::from(2);
    };
    let every = match flag(args, "--every") {
        None => Some(1),
        Some("off") => None,
        Some(n) => match n.parse::<u32>() {
            Ok(n) if n > 0 => Some(n),
            _ => {
                eprintln!("sim-run full: --every is a number above 0, or off");
                return ExitCode::from(2);
            }
        },
    };
    let Some(cfg) = FullConfig::named(name) else {
        eprintln!("sim-run full: no configuration {name}; there are {:?}", FullConfig::ALL);
        return ExitCode::from(2);
    };
    let Some(threads) = Setting::named(flag(args, "--threads").unwrap_or("group")) else {
        eprintln!("sim-run full: --threads is one, group, or shared2 to shared4");
        return ExitCode::from(2);
    };
    let plant: Option<&'static str> = flag(args, "--plant").map(|id| &*String::leak(id.to_string()));
    let readers = args.iter().any(|a| a == "--readers");
    quiet_hook();
    let new = || {
        let mut w = FullWorld::new(cfg);
        w.set_threads(threads);
        w.set_plant(plant);
        w.set_every(every);
        if readers {
            w.set_ring_cap(1);
        }
        let mut d = Driver::new(cfg);
        d.set_readers(readers);
        (Exec::new(w), d)
    };
    let (mut exec, mut d) = new();
    let (mut outside, mut node_steps, mut events) = (0u64, 0u64, 0u64);
    let mut refused = std::collections::BTreeMap::<u8, u64>::new();
    let mut hands = [0u64; 13];
    let started = Instant::now();
    for seed in start..start + count {
        match catch_unwind(AssertUnwindSafe(|| run_full_seed(&mut exec, &mut d, seed))) {
            Ok(o) => {
                let c = exec.world().counters;
                println!(
                    "{name} {seed} {} {:016x} heal {} crashes {} cuts {} lost {} gains {}",
                    o.events, o.hash, c.heal, c.crashes, c.cuts, c.lost, c.gains
                );
                let s = d.steps;
                outside += s.starts + s.turns + s.delivers + s.client_ticks;
                node_steps += c.node_steps;
                events += o.events;
                for (code, n) in exec.world().refused() {
                    *refused.entry(*code).or_insert(0) += n;
                }
                for (sum, n) in hands.iter_mut().zip(c.hands) {
                    *sum += n;
                }
            }
            Err(p) => {
                println!("{}", full_red(name, seed, exec.now(), &panic_text(p.as_ref())));
                return ExitCode::from(1);
            }
        }
    }
    let n = count.max(1);
    let micros = u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX);
    eprintln!(
        "a seed (provisional): outside steps {}, Node steps {}, events {}, native time {} us, every {}",
        outside / n,
        node_steps / n,
        events / n,
        micros / n,
        every.map_or_else(|| String::from("off"), |e| e.to_string())
    );
    // spec/SHELL.md 2.15, HT3's pick 13, the codes by number here.
    let codes: Vec<String> = refused.iter().map(|(code, n)| format!("{code} {n}")).collect();
    eprintln!("refused {name}: {}", codes.join(", "));
    let forms: Vec<String> = (1..hands.len()).map(|f| format!("{f} {}", hands[f])).collect();
    eprintln!("handoffs {name}: {}", forms.join(", "));
    println!("{}", full_ok(name, count, plant, readers));
    ExitCode::SUCCESS
}

/// The last line of a `full` run that ends green: the configuration, the
/// count, and the dials it ran with, so a recorded run says which it was.
fn full_ok(name: &str, count: u64, plant: Option<&str>, readers: bool) -> String {
    let off = plant.map(|id| format!(", {id} off")).unwrap_or_default();
    let readers = if readers { ", readers" } else { "" };
    format!("ok full {name}: {count} seeds{off}{readers}")
}

/// The line of a red seed of `full`: the tick it reached, and the first red
/// monitor's text (server/DESIGN.md 2.1, "The seed line").
fn full_red(name: &str, seed: u64, tick: u32, text: &str) -> String {
    format!("FAIL full {name} seed {seed} tick {tick}: {text}")
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("lead") => return lead(&args),
        Some("lead-plants") => return lead_plants(&args),
        Some("kernel-plant") => return kernel_plant(&args),
        Some("lead-scripts") => return lead_scripts(&args),
        Some("lead-scripts-read") => return lead_scripts_read(&args),
        Some("lead-path") => return lead_path(&args),
        Some("lead-sweep") => return lead_sweep(&args),
        Some("lead-cover") => return lead_cover(&args),
        Some("lead-dial") => return lead_dial(&args),
        Some("kernel-events") => return kernel_events(&args),
        Some("full") => return full(&args),
        _ => {}
    }
    let num = |i: usize| args.get(i).and_then(|s| s.parse::<u64>().ok());
    let (Some(mode), Some(start), Some(count)) = (args.first(), num(1), num(2)) else {
        return usage();
    };
    let mut exec = Exec::new(P2World::new(NoSink));
    match mode.as_str() {
        "seeds" => {
            for seed in start..start + count {
                line(seed, exec.run_seed(seed, Chaos::P2));
            }
        }
        "fresh" => {
            for seed in start..start + count {
                line(seed, fresh(&mut exec, seed));
            }
        }
        "time" => {
            let Some(reps) = num(3) else { return usage() };
            // One pass first, not timed, to warm the caches and the allocator.
            for seed in start..start + count {
                let _ = exec.run_seed(seed, Chaos::P2);
            }
            for rep in 0..reps {
                let mut events = 0;
                let t0 = Instant::now();
                for seed in start..start + count {
                    events += exec.run_seed(seed, Chaos::P2).events;
                }
                let ns = t0.elapsed().as_nanos();
                println!("{{\"measure\":\"native\",\"rep\":{rep},\"seeds\":{count},\"ns\":{ns},\"events\":{events}}}");
            }
        }
        _ => return usage(),
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The lines that end two of `lead-sweep`'s shard files of kbg-c0 in a
    /// run where `calls` went red: a red seed, the configuration it
    /// stopped, and the shard's last line. A reader that took the word after
    /// the option on a `FAIL lead sweep` line as a configuration made two
    /// configurations named 3502 and 3507 of the shards' last lines.
    const SHARD_ENDS: [&str; 2] = [
        "calls 3 47091 11cf9bf08795a08f 0\n\
         FAIL lead sweep kbg-c0 calls seed 5: monitor: finish: not settled after 200 calm ticks: client 5 ask 578 has no last answer\n\
         cover calls calls 1267\n\
         heal calls 186 200 0\n\
         digest calls 2 cdee2a6ea52cee2b\n\
         FAIL lead calls kbg-c0: stopped by a red seed after 2 seeds\n\
         digest listen 500 8667f8668beaf668\n\
         ok lead listen kbg-c0: 500 seeds\n\
         FAIL lead sweep kbg-c0: 3502 seeds, 1 red\n",
        "calls 14 33952 dfd055e19e195462 0\n\
         FAIL lead sweep kbg-c0 calls seed 16: monitor: finish: not settled after 200 calm ticks: client 5 ask 558 has no last answer\n\
         heal calls 150 200 0\n\
         digest calls 7 eb204530f479cf44\n\
         FAIL lead calls kbg-c0: stopped by a red seed after 7 seeds\n\
         digest listen 500 713b4cb75115460c\n\
         ok lead listen kbg-c0: 500 seeds\n\
         FAIL lead sweep kbg-c0: 3507 seeds, 1 red\n",
    ];

    #[test]
    fn a_shards_fail_lines_are_never_read_as_a_configuration() {
        let mut by = BTreeMap::new();
        for text in SHARD_ENDS {
            read_shard(text, &mut by);
        }
        let names: Vec<&str> = by.keys().map(String::as_str).collect();
        assert_eq!(names, ["calls", "listen"], "only the page's configurations are read");
        assert_eq!(by["calls"].red, 2, "each red seed counts once, under its configuration");
        assert!(by["calls"].stopped);
        assert_eq!(by["calls"].seeds, 9);
        assert_eq!(by["calls"].heal, 186);
        assert_eq!(by["listen"].red, 0);
        assert!(!by["listen"].stopped);
        // A word in a configuration's place that is not one of the page's
        // is never read as one, on any line.
        read_shard(
            "FAIL lead sweep kbg-c0 3502 seed 9: x\nFAIL lead 3507 kbg-c0: stopped\ncover 3502 calls 7\nheal 3502 1 200 0\n",
            &mut by,
        );
        let names: Vec<&str> = by.keys().map(String::as_str).collect();
        assert_eq!(names, ["calls", "listen"]);
    }

    #[test]
    fn each_configuration_asked_for_has_all_its_seeds() {
        // A shard that died part way, or a configuration left out, leaves
        // fewer seeds than were asked for. The cover reader once summed
        // whatever it found and said `ok`: `lag` has no minimum, so a sweep
        // with no `lag` passed whole.
        let mut by = BTreeMap::new();
        read_shard("base 1 9 0 0\ndigest base 500 1\nok lead base ka-c1: 500 seeds\n", &mut by);
        read_shard("digest base 500 2\ndigest tail 499 3\n", &mut by);
        assert_eq!(seed_gaps(&by, &["base"], 1000), ["tail was not asked for"]);
        assert_eq!(
            seed_gaps(&by, &["base", "tail", "lag"], 1000),
            ["tail ran 499 of its 1000 seeds", "lag was not run"],
            "each configuration asked for has all its seeds"
        );
        // A configuration a red seed stopped has fewer seeds on purpose: the
        // red seed already fails the sweep.
        let mut by = BTreeMap::new();
        for text in SHARD_ENDS {
            read_shard(text, &mut by);
        }
        assert_eq!(seed_gaps(&by, &["calls", "listen"], 1000), Vec::<String>::new());
    }

    #[test]
    fn the_two_readings_files_are_never_summed_as_one() {
        // Two shards of `base` ran writes-only, one of `tail` with calls.
        let mut by = BTreeMap::new();
        read_shard("digest base 500 1\nworld base writes-only\nok lead base kag-c0: 500 seeds, writes-only\n", &mut by);
        read_shard(
            "digest base 500 2\nworld base writes-only\ndigest tail 500 3\nok lead tail kag-c0: 500 seeds\n",
            &mut by,
        );
        assert_eq!((by["base"].shards, by["base"].writes_only), (2, 2));
        assert_eq!(world_gaps(&by, true), ["tail has 1 of its 1 shards run with calls"]);
        assert_eq!(world_gaps(&by, false), ["base has 2 of its 2 shards run writes-only"]);
        by.remove("tail");
        assert_eq!(world_gaps(&by, true), Vec::<String>::new());
        // A world line with any other last word, or naming no configuration
        // of the page's, is not read.
        read_shard("world base calls\nworld 3502 writes-only\n", &mut by);
        assert_eq!(by.keys().collect::<Vec<_>>(), ["base"]);
        assert_eq!(by["base"].writes_only, 2);
    }

    #[test]
    fn a_run_named_the_kernels_is_held_to_steps_through_the_kernels_door() {
        use std::cell::Cell;
        // The count of steps is given by hand here, so the test reads no
        // count another test's thread moves. A run named the kernel's that
        // moved no step was not the kernel's; one that moved a step was.
        let steps = Cell::new(7u64);
        let read = || steps.get();
        assert_eq!(held_to_the_kernel(Core::Kernel, read, || "the model ran"), ("the model ran", false));
        assert_eq!(held_to_the_kernel(Core::Kernel, read, || steps.set(steps.get() + 1)), ((), true));
        // The model's path is never asked for a step.
        assert_eq!(held_to_the_kernel(Core::Model, read, || 3), (3, true));
        assert_eq!(held_to_the_kernel(Core::Model, read, || steps.set(steps.get() + 1)), ((), true));
        // With the door's own count: the `call-behind` path on the kernel's
        // path goes through the door, under the pick. (Another thread's
        // run can only add steps, so this half cannot fail for it.)
        let (ran, kernels) = held_to_the_kernel(Core::Kernel, door_steps, || call_behind::<KernelPath>(KERNEL_BUILT));
        assert!(ran.is_ok() && kernels, "{ran:?}");
    }

    #[test]
    fn a_seeds_two_counts_are_read_from_its_world_each_by_itself() {
        // No seed of the record sends a copy of a call a leader took, so
        // no run of the kernel's path shows the second count above 0, and
        // a runner that wrote 0 for it passed every test (found by a plant
        // at the fix round of D4's reviews). The page's plant s17 makes
        // such copies: a relay that answers `retry`, so the client sends a
        // call a leader took again. Under the pick the copy is judged a
        // repeat, and on these seeds no monitor is red. The kernel's path
        // refuses that plant by name, so the seeds here run on the model's
        // path; the counts are the world's, the same code on both paths.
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
    fn a_plant_of_the_worlds_caught_outside_its_row_is_not_caught() {
        // A catch counts only by a monitor of the plant's own row on the
        // page, in its seeds and in each of its scripts. A review took the
        // check out of the seeds' half and every test passed: no test had
        // a catch outside a row. First s13's row as the page has it. Then
        // the same plant under a row that names another monitor than the
        // one that catches it: its seeds alone, then its script alone.
        let s13 = *PLANTS.iter().find(|r| r.id == "s13").unwrap();
        let heal = Config::BASE.heal_ticks;
        let (good, line) = world_plant(&s13, KERNEL_BUILT, 3, heal);
        assert_eq!(
            (good, line.as_str()),
            (true, "s13 stream-numbers.15 caught by finish at seed 1 of calls; scenario nested: caught by finish")
        );
        let seeds = PlantRow { monitors: &["calls"], scenarios: &[], ..s13 };
        let (good, line) = world_plant(&seeds, KERNEL_BUILT, 3, heal);
        let outside = "s13 stream-numbers.15 caught by finish at seed 1 of calls, OUTSIDE its row: monitor: finish:";
        assert!(!good && line.starts_with(outside), "{good}: {line}");
        let script = PlantRow { monitors: &["calls"], config: "", ..s13 };
        let (good, line) = world_plant(&script, KERNEL_BUILT, 3, heal);
        let outside = "s13 stream-numbers.15; scenario nested: caught by finish, OUTSIDE its row: monitor: finish:";
        assert!(!good && line.starts_with(outside), "{good}: {line}");
    }

    #[test]
    fn a_cover_reads_which_option_each_shard_ran() {
        // The frame's (n): a shard file ends with `lead-sweep`'s own last
        // line, which names its option.
        let good =
            "digest base 500 1\nok lead base kag-c0: 500 seeds\nok lead sweep kag-c0: 500 seeds, 0 red, kernel path\n";
        assert_eq!(shard_option(good), Some("kag-c0"));
        assert_eq!(shard_option(SHARD_ENDS[0]), Some("kbg-c0"), "a red sweep's last line names its option too");
        assert_eq!(option_gap("s", good, "kag-c0"), None);
        assert_eq!(option_gap("s", SHARD_ENDS[1], "kbg-c0"), None);
        // Another option's shard fails by name.
        assert_eq!(
            option_gap("w/sweep-1.txt", good, "ka-c0"),
            Some("the shard w/sweep-1.txt ran kag-c0, not ka-c0".to_string())
        );
        // No sweep's last line at the end: an empty file, a shard cut
        // short, a red seed's line (no colon after its option), a
        // configuration's last line, a blank last line, a cover's line.
        for cut in [
            "",
            "\n",
            "digest base 500 1\n",
            "calls 3 47091 11cf9bf08795a08f 0\n",
            "FAIL lead sweep kbg-c0 calls seed 5: monitor: finish: not settled\n",
            "ok lead listen kbg-c0: 500 seeds\n",
            "ok lead sweep kag-c0: 4 seeds, 0 red\n\n",
            "ok lead sweep kag-c0 4 seeds, 0 red\n",
            "ok lead cover kag-c0: 31 of 31 minima met\n",
            "okay lead sweep kag-c0: 4 seeds, 0 red\n",
        ] {
            assert_eq!(shard_option(cut), None, "{cut:?}");
            assert_eq!(
                option_gap("s", cut, "kag-c0"),
                Some("the shard s does not end with a sweep's last line".to_string()),
                "{cut:?}"
            );
        }
    }

    #[test]
    fn an_option_under_test_fails_its_cover_on_an_order_break_after_a_definite_answer() {
        // The frame's (n), the page's condition 2: the cover's own line is
        // held to the `order` count. Two shards of `calls` with breaks
        // after a definite answer, and `base` with breaks after another
        // answer only, which judge nothing.
        let mut by = BTreeMap::new();
        read_shard(
            "order base definite 0 unknown 3 pairs 100 first-definite none first-unknown 5@9\n\
             order calls definite 2 unknown 0 pairs 50 first-definite 7@22 first-unknown none\n",
            &mut by,
        );
        read_shard("order calls definite 1 unknown 4 pairs 50 first-definite 8@30 first-unknown 2@11\n", &mut by);
        assert_eq!((by["base"].order.0, by["calls"].order.0), (0, 3));
        assert_eq!(
            order_gaps(&by, "kag-c0", false),
            ["calls has 3 pairs broken after a definite answer, and kag-c0 is under test"]
        );
        // The control is not under test: its count must be above 0.
        assert_eq!(order_gaps(&by, "ka-c0", true), Vec::<String>::new());
        by.remove("calls");
        assert_eq!(order_gaps(&by, "kag-c0", false), Vec::<String>::new());
        // The edge: one pair broken after a definite answer is a gap.
        let mut by = BTreeMap::new();
        read_shard("order calls definite 1 unknown 0 pairs 50 first-definite 8@30 first-unknown none\n", &mut by);
        assert_eq!(
            order_gaps(&by, "kag-c0", false),
            ["calls has 1 pairs broken after a definite answer, and kag-c0 is under test"]
        );
    }

    #[test]
    fn the_writes_only_reading_asks_no_monitor_of_calls_and_reads_only_in_listen() {
        assert_eq!(monitors_wanted("base", false).len(), 14);
        assert_eq!(monitors_wanted("listen", false).len(), 15);
        let base = monitors_wanted("base", true);
        assert_eq!(base.len(), 12);
        assert!(!base.contains(&"calls") && !base.contains(&"reads") && !base.contains(&"mirror"));
        let listen = monitors_wanted("listen", true);
        assert_eq!(listen.len(), 14);
        assert!(!listen.contains(&"calls") && listen.contains(&"reads") && listen.contains(&"mirror"));
    }

    /// Whether a seed of `cfg` under `opt` is green with no plant.
    fn green(cfg: Config, opt: StreamOption, seed: u64) -> bool {
        let mut e = Exec::new(LeadWorld::<ModelPath>::new(cfg, opt));
        catch_unwind(AssertUnwindSafe(|| run_lead_seed(&mut e, seed))).is_ok()
    }

    #[test]
    fn under_kbg_c0_s04_is_caught_on_calls_only_where_calls_is_green() {
        // Seed 5 of `calls` is red under kbg-c0 with no plant at the page's
        // heal (it needs 251 calm ticks). The plant runner once read s04's
        // red at seed 5 as its catch, by `finish`, outside s04's row; and
        // with s04's K-b form not built, no other seed caught it.
        let opt = StreamOption::parse("kbg-c0").expect("an option");
        let cfg = Config::CALLS;
        let row = Plant::S04.row().expect("s04's row");
        let c = plant_catch(cfg, opt, Plant::S04, 200);
        let (seed, msg) = c.first.expect("s04 is caught");
        assert!(green(cfg, opt, seed), "the catch's seed {seed} is green with no plant");
        assert!(row.monitors.contains(&monitor_of(&msg).as_str()), "caught by a monitor of its row: {msg}");
        for s in &c.skipped {
            assert!(!green(cfg, opt, *s), "a skipped seed {s} is red with no plant");
        }
    }

    #[test]
    fn a_plant_counted_only_if_reached_fails_when_reached_and_not_caught() {
        // s10 in the writes-only reading counts only if reached (the
        // kernel's design, 4.1). The runner once called every s10 that no
        // seed caught "unproven: not reached", reached or not, so in that
        // reading s10 could never fail.
        let missed = |reached: u64| Catch { tried: 200, reached, ..Catch::default() };
        assert_eq!(shown(missed(3), true), Shown::Missed(3), "reached and not caught is a miss");
        assert_eq!(shown(missed(0), true), Shown::NotReached, "reached on no seed tried counts neither way");
        assert_eq!(shown(missed(0), false), Shown::Missed(0), "any other plant not caught is a miss");
        let caught = Catch { first: Some((4, "monitor: answers: x".into())), tried: 4, reached: 1, ..Catch::default() };
        assert_eq!(shown(caught, true), Shown::Caught(4, "monitor: answers: x".into()));
        // On the model's world: s10 on `tail`'s writes-only seeds is
        // reached, and caught at the first seed tried.
        let opt = StreamOption::parse("kag-c0").expect("an option");
        let tail = Config { writes_only: true, ..Config::TAIL };
        let c = plant_catch(tail, opt, Plant::S10, 3);
        assert!(matches!(shown(c, true), Shown::Caught(1, ref m) if monitor_of(m) == "answers"));
        // A plant with no reach counter counts no reach.
        let c = plant_catch(tail, opt, Plant::M2, 1);
        assert_eq!((c.first.map(|f| f.0), c.reached), (Some(1), 0));
        // The count of seeds that reached a plant, on the model's world:
        // no plant, which no seed catches, read by s10's counter, which
        // rises on `tail`'s writes-only seeds with or without s10. Each
        // seed tried that reached it counts, and the run reads as a miss.
        let c = plant_catch_by::<ModelPath>(tail, opt, Plant::None, 3, |t| Plant::S10.reached(t));
        assert_eq!((c.first.as_ref(), c.tried), (None, 3), "no plant is caught");
        assert!(matches!(shown(c, true), Shown::Missed(n) if n > 0), "reached, not caught: a miss");
    }

    fn args(words: &[&str]) -> Vec<String> {
        words.iter().map(|w| (*w).to_string()).collect()
    }

    fn code(c: ExitCode) -> String {
        format!("{c:?}")
    }

    #[test]
    fn only_names_a_plant_the_run_has() {
        // `--only` with an id the run does not hold once ran no plant and
        // ended `ok lead plants kag-c0: 0 of 0`: an unknown id, or with
        // `--writes-only` a plant that is not a stage-B one, such as s09.
        let two = code(ExitCode::from(2));
        for only in ["nosuch", "s09", "M2,s09"] {
            let a = args(&["lead-plants", "--option", "kag-c0", "--writes-only", "--only", only]);
            assert_eq!(code(lead_plants(&a)), two, "--only {only}");
        }
        let a = args(&["lead-plants", "--option", "kag-c0", "--only", "nosuch"]);
        assert_eq!(code(lead_plants(&a)), two);
        assert_eq!(plants_left_out(&["M2", "s09"], true, StreamOption::parse("kag-c0").expect("an option")), ["s09"]);
        assert!(plants_left_out(&["M2", "s09"], false, StreamOption::parse("kag-c0").expect("an option")).is_empty());
    }

    #[test]
    fn lead_path_refuses_the_writes_only_reading() {
        // The cost behind a call is read only with calls (stage D). The
        // mode once ignored the flag and ran with calls.
        let a = args(&["lead-path", "--option", "kag-c0", "--writes-only"]);
        assert_eq!(code(lead_path(&a)), code(ExitCode::from(2)));
    }

    #[test]
    fn the_path_dial_is_the_models_unless_it_names_the_kernels() {
        let dial = |w: &[&str]| path_dial(&args(w), "lead");
        assert_eq!(dial(&["lead", "base"]), Some(Core::Model), "the model's path is the default");
        assert_eq!(dial(&["lead", "--path", "model"]), Some(Core::Model));
        assert_eq!(dial(&["lead", "--path", "kernel"]), Some(Core::Kernel));
        assert_eq!(dial(&["lead", "--path", "kernels"]), None, "no other word is a path");
        assert_eq!(dial(&["lead", "--path"]), None, "a flag with no word is not the default");
        assert_eq!((on_path(Core::Model), on_path(Core::Kernel)), ("", ", kernel path"));
    }

    #[test]
    fn lead_path_takes_the_kernels_path_and_every_mode_refuses_a_path_that_is_not_one() {
        // Since step D4 the cost behind a call is read on the kernel's
        // path too, for the option the kernel builds and for its control,
        // and for no other. (tests/kernel.rs reads the lines it prints,
        // and runs the control there, in a process of its own: under the
        // control the path switches a rule off, and the switch is one for
        // every thread of this test run.)
        let two = code(ExitCode::from(2));
        let a = args(&["lead-path", "--option", "kag-c0", "--path", "kernel"]);
        assert_eq!(code(lead_path(&a)), code(ExitCode::SUCCESS));
        let a = args(&["lead-path", "--option", "ka-c1", "--path", "kernel"]);
        assert_eq!(code(lead_path(&a)), two, "the kernel's path runs kag-c0 and its control");
        let a = args(&["lead-path", "--option", "kag-c0", "--path", "core"]);
        assert_eq!(code(lead_path(&a)), two);
        for mode in ["lead", "lead-sweep", "lead-cover", "lead-scripts"] {
            let a = args(&[mode, "--option", "kag-c0", "--path", "core"]);
            let c = match mode {
                "lead" => lead(&a),
                "lead-sweep" => lead_sweep(&a),
                "lead-scripts" => lead_scripts(&a),
                _ => lead_cover(&a),
            };
            assert_eq!(code(c), two, "{mode} refuses a path that is not one");
        }
    }

    #[test]
    fn the_kernels_plants_refuse_what_the_kernel_does_not_run() {
        // Each is refused before a part's process starts. A run that read
        // a page plant's id as a rule's, or a row the reading does not
        // hold, would run no kernel plant and could end `ok`.
        let two = code(ExitCode::from(2));
        let plants = |option: &str, more: &[&str]| {
            let mut a = args(&["lead-plants", "--option", option, "--path", "kernel"]);
            a.extend(args(more));
            code(lead_plants(&a))
        };
        let kag = |more: &[&str]| plants("kag-c0", more);
        assert_eq!(kag(&["--writes-only", "--only", "M2"]), two, "--only takes rule ids, not the page's");
        assert_eq!(kag(&["--writes-only", "--only", "writer-time.3,nosuch"]), two);
        assert_eq!(kag(&["--writes-only", "--max", "0"]), two);
        // Writes-only reads stage B's rows alone: no row of stage D, and
        // none of the client's or the world's plants.
        assert_eq!(kag(&["--writes-only", "--only", "stream-numbers.16"]), two);
        assert_eq!(kag(&["--writes-only", "--only", "s01"]), two);
        // With calls: rule ids of the 34 rows, and s01, s02 and s13.
        assert_eq!(kag(&["--only", "M2"]), two, "a page plant on a switch is named by its rule id");
        assert_eq!(kag(&["--only", "s09"]), two, "s09 is not plantable on the kernel");
        assert_eq!(kag(&["--only", "stream-numbers.16,nosuch"]), two);
        assert_eq!(kag(&["--max", "0"]), two);
        assert_eq!(plants("ka-c1", &["--writes-only"]), two, "the kernel's path runs kag-c0 and its control");
        assert_eq!(plants("ka-c1", &[]), two);
        // The control: no kernel plant, no writes-only reading, and s13
        // does not apply to it.
        assert_eq!(plants("ka-c0", &["--only", "writer-time.3"]), two);
        assert_eq!(plants("ka-c0", &["--only", "s13"]), two);
        assert_eq!(plants("ka-c0", &["--writes-only"]), two);
        let part = |w: &[&str]| code(kernel_plant(&args(w)));
        assert_eq!(part(&["kernel-plant", "M2", "base", "--option", "kag-c0", "--writes-only"]), two);
        assert_eq!(part(&["kernel-plant", "writer-time.3", "tail", "--option", "kag-c0", "--writes-only"]), two);
        assert_eq!(part(&["kernel-plant", "writer-time.3", "tail", "--option", "kag-c0"]), two);
        assert_eq!(part(&["kernel-plant", "writer-time.3"]), two);
        // A part is of the table the run reads: `tail` is a part of
        // `stream-numbers.5`'s row with calls only, and stage D's rows are
        // no rows writes-only.
        assert_eq!(part(&["kernel-plant", "stream-numbers.5", "tail", "--option", "kag-c0", "--writes-only"]), two);
        assert_eq!(part(&["kernel-plant", "stream-numbers.16", "calls", "--option", "kag-c0", "--writes-only"]), two);
        assert_eq!(part(&["kernel-plant", "stream-numbers.16", "base", "--option", "kag-c0"]), two);
        assert_eq!(part(&["kernel-plant", "s13", "calls", "--option", "kag-c0"]), two, "s13 is no rule id");
        assert_eq!(part(&["kernel-plant", "stream-numbers.16", "calls", "--option", "ka-c0"]), two, "the control");
        assert_eq!(part(&["kernel-plant", "stream-numbers.16", "calls", "--option", "ka-c1"]), two);
    }

    #[test]
    fn the_pages_plants_caught_are_counted_by_every_row_that_carries_them() {
        // With calls the 34 rows carry 27 of the page's plants. X5 sits on
        // two rows, so it is caught only when both are.
        let rows: Vec<&KernelPlantRow> = KERNEL_PLANTS_CALLS.iter().collect();
        let all: Vec<&str> = rows.iter().map(|r| r.id).collect();
        assert_eq!(page_plants_caught(&rows, &all), (27, 27));
        let less = |id: &str| -> Vec<&str> { all.iter().copied().filter(|x| *x != id).collect() };
        assert_eq!(page_plants_caught(&rows, &less("writer-judging.2")), (26, 27), "X5, on `.2` and `.10`");
        assert_eq!(page_plants_caught(&rows, &less("writer-judging.10")), (25, 27), "X5 and s15");
        assert_eq!(page_plants_caught(&rows, &less("writer-time.3")), (27, 27), "a row with no page plant");
        assert_eq!(page_plants_caught(&rows, &less("writer-judging.5")), (24, 27), "M2, M2r and X3");
        assert_eq!(page_plants_caught(&rows, &[]), (0, 27));
        // Stage B's rows carry 21.
        let stage_b: Vec<&KernelPlantRow> = KERNEL_PLANTS.iter().collect();
        let ids: Vec<&str> = stage_b.iter().map(|r| r.id).collect();
        assert_eq!(page_plants_caught(&stage_b, &ids), (21, 21));
    }

    #[test]
    fn a_scripts_run_reads_as_the_record_only_when_the_free_lists_script_alone_fails() {
        // The kernel's record reads its scripts' run by `scripts_read`: 20
        // pass, `remove-add-write` fails holding the removed place back,
        // and the last line says 20 of 21 on the kernel's path.
        let pass = |n: &str| format!("scenario {n}: passes: x 1; y 2");
        let run = |change: &dyn Fn(&mut Vec<String>)| -> Option<String> {
            let mut lines: Vec<String> = SCENARIOS
                .iter()
                .map(|n| if *n == FREE_LIST_SCRIPT { FREE_LIST_FAIL.to_string() } else { pass(n) })
                .collect();
            lines.push("FAILED lead scripts kag-c0: 20 of 21, kernel path".to_string());
            change(&mut lines);
            scripts_read(&(lines.join("\n") + "\n"), "kag-c0")
        };
        assert_eq!(run(&|_| ()), None, "exactly the 20 of 21");
        let at = |n: &str| SCENARIOS.iter().position(|s| *s == n).expect("a script");
        // Another script fails.
        let bad = run(&|l| l[at("chain")] = "FAIL scenario chain: monitor: judge: x".to_string());
        assert!(bad.is_some_and(|w| w.starts_with("a line that is not a pass and not remove-add-write's")));
        // `remove-add-write` fails another way.
        let bad = run(&|l| l[at(FREE_LIST_SCRIPT)] = "FAIL scenario remove-add-write: monitor: rows: x".to_string());
        assert!(bad.is_some_and(|w| w.starts_with("a line that is not a pass")));
        // It passes: 21 of 21 is not this reading, which must change first.
        let bad = run(&|l| {
            l[at(FREE_LIST_SCRIPT)] = pass(FREE_LIST_SCRIPT);
            *l.last_mut().expect("a line") = "ok lead scripts kag-c0: 21 of 21, kernel path".to_string();
        });
        assert!(bad.is_some_and(|w| w.starts_with("its last line is not")));
        // A script's line is missing, a script passes twice, a script the
        // page does not have, and the fail line twice.
        assert_eq!(
            run(&|l| {
                l.remove(at("nested"));
            }),
            Some("nested does not pass".to_string())
        );
        assert_eq!(run(&|l| l[at("nested")] = pass("chain")), Some("chain passes twice".to_string()));
        assert_eq!(run(&|l| l.insert(0, pass("other"))), Some("21 scripts pass, and the page has 20".to_string()));
        assert_eq!(
            run(&|l| l.insert(0, FREE_LIST_FAIL.to_string())),
            Some("remove-add-write fails 2 times, not once".to_string())
        );
        // The other option's run, the model's path's, a writes-only one,
        // and no line at all.
        let bad =
            run(&|l| *l.last_mut().expect("a line") = "FAILED lead scripts ka-c0: 20 of 21, kernel path".to_string());
        assert!(bad.is_some_and(|w| w.starts_with("its last line is not")));
        let bad = run(&|l| *l.last_mut().expect("a line") = "FAILED lead scripts kag-c0: 20 of 21".to_string());
        assert!(bad.is_some());
        assert!(scripts_read("", "kag-c0").is_some_and(|w| w.ends_with("no line")));
        // The mode: one file, of an option the kernel's path runs.
        let two = code(ExitCode::from(2));
        let mode = |w: &[&str]| code(lead_scripts_read(&args(w)));
        assert_eq!(mode(&["lead-scripts-read", "--option", "kag-c0"]), two, "no file");
        assert_eq!(mode(&["lead-scripts-read", "--option", "kag-c0", "/nonexistent/scripts.txt"]), two);
        assert_eq!(mode(&["lead-scripts-read", "--option", "ka-c1", "x"]), two);
        assert_eq!(mode(&["lead-scripts-read", "x"]), two, "no default option");
    }

    #[test]
    fn the_counts_of_call_asks_judged_a_repeat_are_summed_and_must_be_none() {
        // Only the kernel's path with calls reads the counts.
        assert!(repeats_read(Core::Kernel, false));
        assert!(
            !repeats_read(Core::Kernel, true) && !repeats_read(Core::Model, false) && !repeats_read(Core::Model, true)
        );
        let shard = |repeats: &str| format!("digest calls 500 3\npath calls kernel\n{repeats}");
        let none = "repeats calls asks 0 seeds 0 first none taken 0 taken-seeds 0 taken-first none\n";
        let count = |asks, seeds, first| Counted { asks, seeds, first };
        let mut by = BTreeMap::new();
        read_shard(&shard(none), &mut by);
        read_shard(&shard(none), &mut by);
        assert_eq!((by["calls"].repeats, by["calls"].taken), (Counted::default(), Counted::default()));
        assert_eq!((by["calls"].shards, by["calls"].repeat_shards), (2, 2));
        assert!(repeats_good(&by, "kag-c0", 1000), "no call judged a repeat, and a count from every shard");
        // A shard with a first count above 0: the sums, and the first such
        // seed. The second count stays 0, and the first judges nothing
        // (point 3 as written again, V5-52).
        read_shard(&shard("repeats calls asks 3 seeds 2 first 41 taken 0 taken-seeds 0 taken-first none\n"), &mut by);
        read_shard(&shard("repeats calls asks 1 seeds 1 first 7 taken 0 taken-seeds 0 taken-first none\n"), &mut by);
        assert_eq!((by["calls"].repeats, by["calls"].taken), (count(4, 3, Some(7)), Counted::default()));
        assert!(repeats_good(&by, "kag-c0", 2000), "the first count alone does not fail");
        // A shard that gave no count, or a line that does not read: no
        // count from it, and the sum is not read as none. A line in the
        // form before the second count, without its three numbers, is no
        // count either.
        let mut by = BTreeMap::new();
        read_shard(&shard(none), &mut by);
        read_shard(&shard(""), &mut by);
        assert_eq!((by["calls"].shards, by["calls"].repeat_shards), (2, 1));
        assert!(!repeats_good(&by, "kag-c0", 1000));
        for bad in [
            "repeats calls asks x seeds 0 first none taken 0 taken-seeds 0 taken-first none\n",
            "repeats calls asks 0 seeds 0 first never taken 0 taken-seeds 0 taken-first none\n",
            "repeats calls asks 0 seeds 0 first none taken x taken-seeds 0 taken-first none\n",
            "repeats calls asks 0 seeds 0 first none taken 0 taken-seeds x taken-first none\n",
            "repeats calls asks 0 seeds 0 first none taken 0 taken-seeds 0 taken-first never\n",
            "repeats calls asks 0 seeds 0 first none taken 0 taken-seeds 0\n",
            "repeats calls asks 0 seeds 0 first none\n",
            "repeats calls asks 0 seeds 0\n",
            "repeats nope asks 0 seeds 0 first none taken 0 taken-seeds 0 taken-first none\n",
            "repeats calls sum 0 seeds 0 first none taken 0 taken-seeds 0 taken-first none\n",
            "repeats calls asks 0 seeds 0 first none took 0 taken-seeds 0 taken-first none\n",
            "repeats calls asks 0 seeds 0 first none taken 0 seeds 0 taken-first none\n",
            "repeats calls asks 0 seeds 0 first none taken 0 taken-seeds 0 first none\n",
        ] {
            let mut by = BTreeMap::new();
            read_shard(&shard(bad), &mut by);
            assert_eq!(by["calls"].repeat_shards, 0, "{bad}");
            assert!(!repeats_good(&by, "kag-c0", 500), "{bad}");
        }
    }

    #[test]
    fn a_copy_of_a_call_a_leader_took_judged_a_repeat_fails_the_count_by_itself() {
        // The frame's (m): the second count is summed beside the first,
        // with its seeds and its first seed, and above 0 it is not good,
        // whatever the first count reads.
        let shard = |c: &str, repeats: &str| format!("digest {c} 500 3\npath {c} kernel\n{repeats}");
        let count = |asks, seeds, first| Counted { asks, seeds, first };
        let mut by = BTreeMap::new();
        read_shard(
            &shard("calls", "repeats calls asks 5 seeds 4 first 12 taken 2 taken-seeds 1 taken-first 40\n"),
            &mut by,
        );
        read_shard(
            &shard("calls", "repeats calls asks 1 seeds 1 first 7 taken 1 taken-seeds 1 taken-first 9\n"),
            &mut by,
        );
        read_shard(
            &shard("links", "repeats links asks 2 seeds 2 first 3 taken 0 taken-seeds 0 taken-first none\n"),
            &mut by,
        );
        assert_eq!((by["calls"].repeats, by["calls"].taken), (count(6, 5, Some(7)), count(3, 2, Some(9))));
        assert_eq!((by["links"].repeats, by["links"].taken), (count(2, 2, Some(3)), Counted::default()));
        assert!(!repeats_good(&by, "kag-c0", 1500));
        // The second count alone: a shard's line with no first count and
        // one copy of a taken call. No sweep's world gives such a line,
        // since the second count is part of the first; it shows that the
        // second count fails without the first's help.
        let mut by = BTreeMap::new();
        read_shard(
            &shard("calls", "repeats calls asks 0 seeds 0 first none taken 1 taken-seeds 1 taken-first 9\n"),
            &mut by,
        );
        assert_eq!((by["calls"].repeats, by["calls"].taken), (Counted::default(), count(1, 1, Some(9))));
        assert!(!repeats_good(&by, "kag-c0", 500), "the second count fails by itself");
        // The line a sweep prints is the line the cover reads.
        let line = repeats_line("lag", &count(1, 1, Some(18)), &Counted::default());
        assert_eq!(line, "repeats lag asks 1 seeds 1 first 18 taken 0 taken-seeds 0 taken-first none");
        let mut by = BTreeMap::new();
        read_shard(&shard("lag", &repeats_line("lag", &count(3, 2, Some(18)), &count(2, 1, Some(20)))), &mut by);
        assert_eq!((by["lag"].repeats, by["lag"].taken), (count(3, 2, Some(18)), count(2, 1, Some(20))));
        // A seed's count is added only where it is above 0.
        let mut c = Counted::default();
        c.add(0, 4);
        assert_eq!(c, Counted::default());
        c.add(2, 9);
        c.add(1, 5);
        c.add(0, 1);
        assert_eq!(c, count(3, 2, Some(9)), "a sweep's seeds come in rising order: the first counted is the first");
    }

    #[test]
    fn a_kernel_plants_part_is_caught_only_where_its_process_reached_the_marker() {
        let p = |out: &str, code: i32, hit: bool| part_shown(out, Some(code), hit);
        let caught = "x\npart caught monitor by judge at seed 3\n";
        assert_eq!(p(caught, 0, true), Part::Caught(By::Monitor, "by judge at seed 3".into()));
        assert!(
            matches!(p(caught, 0, false), Part::Broken(ref t) if t.ends_with("never reached the marker")),
            "caught with the marker never reached: the proof fails"
        );
        let missed = "part missed not caught in 200 seeds\n";
        assert_eq!(p(missed, 1, true), Part::Missed("not caught in 200 seeds".into()));
        assert_eq!(p(missed, 1, false), Part::NotReached("not caught in 200 seeds".into()));
        // A line whose word and exit code disagree, a line that does not
        // read, and none at all are broken, never a catch.
        assert!(matches!(p(caught, 1, true), Part::Broken(_)));
        assert!(matches!(p(missed, 0, true), Part::Broken(_)));
        assert!(matches!(p("part caught twice x\n", 0, true), Part::Broken(_)));
        assert!(matches!(part_shown("", None, true), Part::Broken(_)));
        // A row is caught only when every part is.
        let c = |by: By| Part::Caught(by, String::new());
        let (miss, away) = (Part::Missed(String::new()), Part::NotReached(String::new()));
        assert_eq!(row_shown(&[c(By::Monitor), c(By::Monitor)], false), RowShown::Caught { by_monitor: true });
        assert_eq!(row_shown(&[c(By::Monitor), c(By::Fault)], false), RowShown::Caught { by_monitor: false });
        assert_eq!(row_shown(&[c(By::Monitor), miss], false), RowShown::Missed);
        assert_eq!(row_shown(&[c(By::Monitor), Part::NotReached(String::new())], false), RowShown::Missed);
        assert_eq!(row_shown(&[], false), RowShown::Missed, "a row with no part is not caught");
        // Counted only if reached: unproven only when no part reached.
        assert_eq!(row_shown(&[Part::NotReached(String::new())], true), RowShown::Unproven);
        assert_eq!(row_shown(&[away], false), RowShown::Missed);
        assert_eq!(row_shown(&[Part::Missed(String::new())], true), RowShown::Missed);
    }

    #[test]
    fn a_kernel_plants_catch_is_what_its_row_names() {
        let row = |id: &str| KernelPlantRow::named(id).expect("a kernel plant");
        assert_eq!(catch_of(row("writer-time.3"), "monitor: time: x"), Some(By::Monitor));
        assert_eq!(catch_of(row("writer-time.3"), "monitor: judge: x"), None, "outside its row");
        let fault = "row-store.2: a tail row's span 3..9 is not inside entry 4";
        assert_eq!(catch_of(row("row-store.9"), fault), Some(By::Fault));
        assert_eq!(catch_of(row("row-store.1"), fault), None, "a fault its row does not name");
        assert_eq!(catch_of(row("row-store.9"), "row-store.29: x"), None, "the id, then `: `");
        assert_eq!(caught_by(By::Fault, fault), "a kernel fault naming row-store.2");
        let crc = "batch-checksum.1: entry 7 does not read as a batch: Crc";
        assert_eq!(catch_of(row("batch-checksum.1"), crc), Some(By::Fault));
        // The minimum's floor is the page's number scaled to the seeds tried.
        assert_eq!((floor_of(10_000, 200), floor_of(10_000, 1000), floor_of(10_000, 7)), (2000, 10_000, 70));
        assert_eq!(
            t4_line(25, 20, 29),
            "T4: 25 of 29 switchable ids caught, 20 of them by a monitor in every part; the bar is 25: met"
        );
        assert!(t4_line(24, 24, 29).ends_with("the bar is 25: NOT met"));
        // With calls the rows are 33 and the bar 29, by the same rule.
        assert_eq!(
            t4_line(29, 29, 33),
            "T4: 29 of 33 switchable ids caught, 29 of them by a monitor in every part; the bar is 29: met"
        );
        assert!(t4_line(28, 28, 33).ends_with("the bar is 29: NOT met"));
        assert_eq!((t4_bar(28), t4_bar(29), t4_bar(30), t4_bar(32), t4_bar(33), t4_bar(34)), (24, 25, 26, 28, 29, 29));
        // A row with calls is found only in the table with calls.
        let calls = |id: &str| KernelPlantRow::named_in(false, id).expect("a row with calls");
        assert_eq!(catch_of(calls("stream-numbers.16"), "monitor: order: x"), Some(By::Monitor));
        assert_eq!(catch_of(calls("stream-numbers.16"), "monitor: calls: x"), None, "outside s19's row");
        assert_eq!(catch_of(calls("stream-numbers.5"), "monitor: finish: x"), Some(By::Monitor), "s03's row");
        assert_eq!(catch_of(row("stream-numbers.5"), "monitor: finish: x"), None, "not stage B's row");
        assert!(KernelPlantRow::named_in(true, "stream-numbers.16").is_none());
    }

    #[test]
    fn a_seed_on_the_kernels_path_runs_whole() {
        // Since step B8 every input a writes-only seed gives is built, so
        // such a seed runs whole on the kernel's path. Since step D1 the
        // kernel takes a call, since step D2 a hand-in, and since step D3
        // it refuses an ask behind a live call `retry`, as the plain model
        // does under `kag-c0`: a seed that draws calls runs whole too.
        // (tests/kernel.rs reads the lines they print.)
        let a = args(&["lead", "base", "1", "1", "--option", "kag-c0", "--writes-only", "--path", "kernel"]);
        assert_eq!(code(lead(&a)), code(ExitCode::SUCCESS));
        let a = args(&["lead", "calls", "1", "1", "--option", "kag-c0", "--path", "kernel"]);
        assert_eq!(code(lead(&a)), code(ExitCode::SUCCESS));
    }

    #[test]
    fn the_two_paths_files_are_never_summed_as_one() {
        // A shard of `base` ran on the kernel's path, one of `tail` on the
        // model's.
        let mut by = BTreeMap::new();
        read_shard("digest base 0 0\nworld base writes-only\npath base kernel\n", &mut by);
        read_shard("digest tail 500 3\nworld tail writes-only\nok lead tail kag-c0: 500 seeds, writes-only\n", &mut by);
        assert_eq!((by["base"].shards, by["base"].kernel, by["tail"].kernel), (1, 1, 0));
        assert_eq!(path_gaps(&by, Core::Kernel), ["tail has 1 of its 1 shards run on the model's path"]);
        assert_eq!(path_gaps(&by, Core::Model), ["base has 1 of its 1 shards run on the kernel's path"]);
        // A path line with any other last word, or naming no configuration
        // of the page's, is not read.
        read_shard("path tail model\npath 3502 kernel\npath tail kernel extra\n", &mut by);
        assert_eq!(by.keys().collect::<Vec<_>>(), ["base", "tail"]);
        assert_eq!(by["tail"].kernel, 0);
    }

    #[test]
    fn kernel_events_bites_only_when_a_table_green_with_every_rule_on_goes_red() {
        assert_eq!(events_verdict(None, 3, 3, 0), (true, "ok kernel-events: 3 of 3 tables green".into()));
        assert!(!events_verdict(None, 3, 2, 0).0, "a red table fails the plain run");
        let id = Some("row-store.1");
        assert_eq!(
            events_verdict(id, 3, 3, 1),
            (true, "ok kernel-events --off row-store.1: it bites: 1 of 3 tables red".into())
        );
        assert_eq!(
            events_verdict(id, 3, 3, 0),
            (false, "FAIL kernel-events --off row-store.1: no table goes red, of 3".into()),
            "a rule no table sees switched off does not bite"
        );
        // A table red with every rule on shows no bite: the red is not the
        // rule's.
        assert!(!events_verdict(id, 3, 2, 1).0);
        // The plain run, which switches nothing off. (tests/kernel.rs runs
        // `--off` in a process of its own: the switch is one for every
        // thread of a test run.)
        assert_eq!(code(kernel_events(&args(&["kernel-events"]))), code(ExitCode::SUCCESS));
        assert_eq!(code(kernel_events(&args(&["kernel-events", "--off"]))), code(ExitCode::from(2)));
    }

    #[test]
    fn lead_dial_is_ok_only_when_no_seed_differs_and_none_is_red() {
        assert_eq!(dial_verdict("kag-c0", 800, 0, 0), (true, "ok lead dial kag-c0: 800 seeds, 0 differ".into()));
        assert_eq!(dial_verdict("kag-c0", 800, 2, 0), (false, "FAIL lead dial kag-c0: 800 seeds, 2 differ".into()));
        assert!(!dial_verdict("kag-c0", 800, 0, 1).0, "a seed red with the dial on fails the check");
        assert!(!dial_verdict("kag-c0", 0, 0, 0).0, "a check of no seed shows nothing");
        // A short block runs, and the mode takes the model's path with
        // calls only.
        let dial = |words: &[&str]| code(lead_dial(&args(words)));
        assert_eq!(
            dial(&["lead-dial", "--option", "kag-c0", "--configs", "calls", "--count", "1"]),
            code(ExitCode::SUCCESS)
        );
        assert_eq!(dial(&["lead-dial"]), code(ExitCode::from(2)), "no default option");
        assert_eq!(dial(&["lead-dial", "--option", "kag-c0", "--path", "kernel"]), code(ExitCode::from(2)));
        assert_eq!(dial(&["lead-dial", "--option", "kag-c0", "--writes-only"]), code(ExitCode::from(2)));
        assert_eq!(dial(&["lead-dial", "--option", "kag-c0", "--configs", "nope"]), code(ExitCode::from(2)));
    }

    #[test]
    fn a_mode_run_in_a_test_leaves_the_panic_hook() {
        // The modes that catch a seed's or a table's panic quiet the hook in
        // the runner. In a test binary the hook is shared by every test, so
        // a quiet one would hide the message of any test that fails after
        // it. The review of step B1 saw a planted failing test lose its text.
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Arc;
        static SEEN: AtomicBool = AtomicBool::new(false);
        const OWN: &str = "the hook test's own panic";
        let before: Arc<dyn Fn(&std::panic::PanicHookInfo<'_>) + Send + Sync> = Arc::from(std::panic::take_hook());
        std::panic::set_hook(Box::new(move |info| {
            if info.payload().downcast_ref::<&str>() == Some(&OWN) {
                SEEN.store(true, Ordering::Relaxed);
            }
            before(info);
        }));
        let _ = lead(&args(&["lead", "base", "1", "1", "--option", "kag-c0", "--writes-only", "--path", "kernel"]));
        let _ = kernel_events(&args(&["kernel-events"]));
        let _ = catch_unwind(|| std::panic::panic_any(OWN));
        drop(std::panic::take_hook());
        assert!(SEEN.load(Ordering::Relaxed), "a mode replaced the test binary's panic hook");
    }

    #[test]
    fn full_s_lines_name_the_dials_and_a_red_seed_s_tick() {
        assert_eq!(full_ok("base", 3, None, false), "ok full base: 3 seeds");
        assert_eq!(full_ok("base", 3, None, true), "ok full base: 3 seeds, readers");
        assert_eq!(full_ok("solo", 1, Some("links.1"), true), "ok full solo: 1 seeds, links.1 off, readers");
        assert_eq!(full_red("solo", 7, 41, "monitor: world: x"), "FAIL full solo seed 7 tick 41: monitor: world: x");
    }

    #[test]
    fn full_refuses_a_configuration_it_does_not_hold_and_runs_one_it_does() {
        let two = code(ExitCode::from(2));
        assert_eq!(code(full(&args(&["full", "leader", "1", "1"]))), two);
        assert_eq!(code(full(&args(&["full", "base", "1"]))), two);
        assert_eq!(code(full(&args(&["full", "solo", "1", "2"]))), code(ExitCode::SUCCESS));
    }

    #[test]
    fn a_plant_is_caught_only_on_a_seed_green_without_it() {
        // Seeds 2 and 3 are red without the plant; with it, 2, 3 and 4 are.
        let red_clean = |s: u64| s == 2 || s == 3;
        let red_planted = |s: u64| (2..=4).contains(&s);
        let c = first_catch(200, |seed, planted| {
            let red = if planted { red_planted(seed) } else { red_clean(seed) };
            if red {
                Err(format!("monitor: judge: seed {seed}"))
            } else {
                Ok(())
            }
        });
        assert_eq!(
            c.first,
            Some((4, "monitor: judge: seed 4".to_string())),
            "the catch is the first seed green without it"
        );
        assert_eq!(c.skipped, [2, 3], "the seeds red without the plant are skipped");
        assert_eq!(c.tried, 2, "seeds 1 and 4; the skipped ones do not count");
        // Skipped seeds do not use up the seeds a plant may try.
        let c = first_catch(4, |seed, planted| if planted || seed < 4 { Err(String::new()) } else { Ok(()) });
        assert_eq!((c.first.map(|f| f.0), c.skipped.as_slice(), c.tried), (Some(4), &[1, 2, 3][..], 1));
    }

    #[test]
    fn a_plants_hunt_that_meets_only_red_seeds_ends_with_nothing_caught() {
        // E13's dated line: a hunt skips at most as many seeds as it may
        // try. Before, a skipped seed counted toward nothing, so a hunt
        // whose every seed was red with the plant and red without it never
        // ended: a review saw `lead-plants` run 17 minutes on such a case.
        let mut runs = 0;
        let c = first_catch(5, |seed, _| {
            runs += 1;
            assert!(seed <= 5, "the hunt went past the seeds it may skip");
            Err("monitor: finish: red with the plant and without it".to_string())
        });
        assert_eq!((c.first.clone(), c.skipped.as_slice(), c.tried), (None, &[1, 2, 3, 4, 5][..], 0));
        assert_eq!(runs, 10, "each seed once with the plant and once without it");
        assert_eq!(shown(c, false), Shown::Missed(0), "nothing caught: the plant is missed");
        // A catch that sits behind more skipped seeds than the hunt may
        // try is not found: the stricter reading.
        let c = first_catch(2, |seed, planted| if planted || seed < 50 { Err(String::new()) } else { Ok(()) });
        assert_eq!((c.first, c.skipped.as_slice(), c.tried), (None, &[1, 2][..], 0));
        // Seeds green with the plant and skipped seeds, mixed: the hunt
        // ends at whichever count is full first.
        let c = first_catch(3, |seed, planted| if planted && seed % 2 == 0 { Ok(()) } else { Err(String::new()) });
        assert_eq!((c.first, c.skipped.as_slice(), c.tried), (None, &[1, 3, 5][..], 2));
    }
}
