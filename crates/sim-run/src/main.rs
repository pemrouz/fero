//! The native runner of the simulator.
//!
//! ```text
//! sim-run seeds <start> <count>          one line per seed: seed, events, trace hash
//! sim-run fresh <start> <count>          the same for the fresh-world scenario
//! sim-run time  <start> <count> <reps>   runs the seeds <reps> times; one line per repeat
//! sim-run lead <config> <start> <count> --option <O> [--plant <P>] [--heal N]
//!                                        the leader-path model: one line per seed,
//!                                        then `ok lead ...` or `FAIL lead ...`
//! sim-run lead-plants --option <O> [--max N] [--only id,...] [--heal N]
//!                                        each built planted mistake on its
//!                                        configuration, then its scenarios
//! sim-run lead-scripts --option <O>      each scripted scenario, clean and with
//!                                        each plant that names it
//! sim-run lead-path --option <O>         the `call-behind` path's counts
//! sim-run lead-sweep --option <O> [--shard i/n] [--from S] [--count N] [--configs a,b] [--control] [--heal N]
//!                                        every configuration's seeds (one shard of
//!                                        them), then per configuration its counts
//! sim-run lead-cover --option <O> [--control] [--sweep-only] [--configs a,b] [--count N] <files...>
//!                                        sums lead-sweep's shard files, checks
//!                                        that each configuration has all its N
//!                                        seeds, and reads each of the page's
//!                                        coverage minima (`--sweep-only`: the
//!                                        sums alone, as for the deep sweep)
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

use sim::exec::{Chaos, Exec, Outcome};
use sim::lead::{
    cover_value, run_lead_seed, Config, Counters, LeadWorld, PathTally, Plant, StreamOption, MINIMA, PLANTS,
};
use sim::lead_monitor::Seen;
use sim::lead_path::ModelPath;
use sim::lead_script::{call_behind, scenario, SCENARIOS};
use sim::p2::{fresh, NoSink, P2World};
use sim::rng::mix;
use std::collections::BTreeMap;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::process::ExitCode;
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

/// A configuration by its name on the page, with the heal dial.
fn config_healed(name: &str, heal: u32) -> Option<Config> {
    Config::named(name).map(|c| Config { heal_ticks: heal, ..c })
}

/// `lead <config> <start> <count> --option <O>`: runs the seeds; a red seed
/// stops the run.
fn lead(args: &[String]) -> ExitCode {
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
    let Some(cfg) = config_healed(name, heal) else {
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
    std::panic::set_hook(Box::new(|_| {}));
    let new = || {
        let mut w = LeadWorld::<ModelPath>::new(cfg, opt);
        w.set_plant(plant);
        Exec::new(w)
    };
    let mut exec = new();
    let mut sum = Counters::default();
    let mut tally = PathTally::default();
    let mut seen = Seen::default();
    let mut order = (0, 0, 0);
    let (mut first_def, mut first_unk): (Earliest, Earliest) = (None, None);
    for seed in start..start + count {
        match catch_unwind(AssertUnwindSafe(|| run_lead_seed(&mut exec, seed))) {
            Ok(o) => {
                line(seed, o);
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
    if heal == Config::BASE.heal_ticks {
        println!("ok lead {name} {oname}: {count} seeds");
    } else {
        println!("ok lead {name} {oname}: {count} seeds, heal {heal}");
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
/// a,b] [--control]`: each configuration's seeds of this shard (those whose
/// distance from `from` is `i` modulo `n`). A red seed stops its
/// configuration; the others still run. After each configuration: its
/// counts, as lines `lead-cover` sums.
fn lead_sweep(args: &[String]) -> ExitCode {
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
    std::panic::set_hook(Box::new(|_| {}));
    let (mut total, mut red) = (0u64, 0u64);
    for name in names {
        let Some(cfg) = config_healed(name, heal) else {
            eprintln!("sim-run lead-sweep: no configuration {name} is built");
            return ExitCode::from(2);
        };
        let new = || Exec::new(LeadWorld::<ModelPath>::new(cfg, opt));
        let mut exec = new();
        let (mut sum, mut tally, mut seen) = (Counters::default(), PathTally::default(), Seen::default());
        let (mut order, mut first_def, mut first_unk) = ((0u64, 0u64, 0u64), None, None);
        let (mut ran, mut digest, mut stopped, mut over) = (0u64, 0u64, false, 0u64);
        for seed in (from..from + count).filter(|s| (s - from) % shards == shard) {
            match catch_unwind(AssertUnwindSafe(|| run_lead_seed(&mut exec, seed))) {
                Ok(o) => {
                    let w = exec.world();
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
        if stopped {
            println!("FAIL lead {name} {oname}: stopped by a red seed after {ran} seeds");
        } else {
            println!("ok lead {name} {oname}: {ran} seeds");
        }
    }
    if red == 0 {
        println!("ok lead sweep {oname}: {total} seeds, 0 red");
        ExitCode::SUCCESS
    } else {
        println!("FAIL lead sweep {oname}: {total} seeds, {red} red");
        ExitCode::from(1)
    }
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
                    s.digest = s.digest.wrapping_add(u64::from_str_radix(w[3], 16).unwrap_or(0));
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
/// `mirror` monitor only where a listener is: `listen`).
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
/// [--count N] files...`: sums the shards, checks that each configuration
/// asked for (by default the page's eight) has all its `N` seeds (by
/// default 1,000), reads each minimum of the page in its configuration,
/// checks that every monitor compared something where its row says it
/// should, and, for the control, that its `order` count after a definite
/// answer in `calls` is above 0.
fn lead_cover(args: &[String]) -> ExitCode {
    let Some((oname, opt)) = option(args, "lead-cover") else { return ExitCode::from(2) };
    let control = args.iter().any(|a| a == "--control");
    if control != (opt == StreamOption::CONTROL) {
        eprintln!("sim-run lead-cover: --control goes with the control option ka-c0, and only with it");
        return ExitCode::from(2);
    }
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
        } else if a == "--option" || a == "--configs" || a == "--count" {
            skip = true;
        } else if !a.starts_with("--") {
            files.push(a.clone());
        }
    }
    let mut by: BTreeMap<String, Swept> = BTreeMap::new();
    for f in &files {
        let Ok(text) = std::fs::read_to_string(f) else {
            eprintln!("sim-run lead-cover: cannot read {f}");
            return ExitCode::from(2);
        };
        read_shard(&text, &mut by);
    }
    let gaps = seed_gaps(&by, &names, count);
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
        println!("ok lead sweep {oname}: {seeds} seeds, 0 red{dial}");
    } else {
        println!("FAIL lead sweep {oname}: {seeds} seeds, {red} red{dial}");
    }
    if sweep_only {
        return if whole { ExitCode::SUCCESS } else { ExitCode::from(1) };
    }
    // The coverage minima.
    let (mut met, mut all) = (0, 0);
    for m in MINIMA.iter().filter(|m| !(control && m.under_test)) {
        all += 1;
        let (value, note) = if m.config == "transfer-drop" {
            match catch_unwind(AssertUnwindSafe(|| sim::lead_script::scenario("transfer-drop", Plant::None, opt))) {
                Ok(Ok(r)) => (r.what.split_whitespace().next().and_then(|n| n.parse::<u64>().ok()), String::new()),
                Ok(Err(e)) => (None, format!(" ({e})")),
                Err(p) => (None, format!(" ({})", panic_text(p.as_ref()))),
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
        let want: Vec<&str> = EVERYWHERE.iter().copied().chain((name == "listen").then_some("mirror")).collect();
        for m in want {
            if s.seen.get(m).copied().unwrap_or(0) == 0 {
                idle.push(format!("{m} in {name}"));
            }
        }
    }
    if idle.is_empty() {
        println!("ok lead monitors {oname}: every monitor compared in every configuration its row names");
    } else {
        println!("FAIL lead monitors {oname}: compared nothing: {}", idle.join(", "));
    }
    if met == all && idle.is_empty() && whole {
        println!("ok lead cover {oname}: {met} of {all} minima met");
        ExitCode::SUCCESS
    } else {
        println!("FAILED lead cover {oname}: {met} of {all} minima met");
        ExitCode::from(1)
    }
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

/// Runs a scripted scenario: `Ok(Ok(what))` when it passed, `Ok(Err(why))`
/// when it did not reach its point, `Err(message)` when something panicked.
fn run_scenario(name: &str, plant: Plant, opt: StreamOption) -> Result<Result<String, String>, String> {
    match catch_unwind(AssertUnwindSafe(|| scenario(name, plant, opt))) {
        Ok(Ok(r)) => Ok(Ok(r.what)),
        Ok(Err(e)) => Ok(Err(e)),
        Err(p) => Err(panic_text(p.as_ref())),
    }
}

/// `lead-scripts --option O`: every scenario with no plant, then with each
/// built plant that names it.
fn lead_scripts(args: &[String]) -> ExitCode {
    let Some((oname, opt)) = option(args, "lead-scripts") else { return ExitCode::from(2) };
    std::panic::set_hook(Box::new(|_| {}));
    let (mut good, mut all) = (0, 0);
    for name in SCENARIOS {
        all += 1;
        match run_scenario(name, Plant::None, opt) {
            Ok(Ok(what)) => {
                good += 1;
                println!("scenario {name}: passes: {what}");
            }
            Ok(Err(why)) => println!("FAIL scenario {name}: {why}"),
            Err(msg) => println!("FAIL scenario {name}: {msg}"),
        }
        for row in PLANTS
            .iter()
            .filter(|r| Plant::BUILT.contains(&r.plant) && r.plant.applies(opt) && r.scenarios.contains(&name))
        {
            all += 1;
            match run_scenario(name, row.plant, opt) {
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
        println!("ok lead scripts {oname}: {good} of {all}");
        ExitCode::SUCCESS
    } else {
        println!("FAILED lead scripts {oname}: {good} of {all}");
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
}

/// Runs seeds 1, 2, ... until one is red with the plant and green without
/// it, at most `max` seeds tried. `run(seed, planted)` runs one seed, with
/// the plant or without it, and gives the panic's text when it is red.
/// Decision E13: a catch counts only on a seed that is green without the
/// plant. A seed red with the plant and red without it is skipped, and the
/// next seed is tried; it does not count toward `max`.
fn first_catch(max: u64, mut run: impl FnMut(u64, bool) -> Result<(), String>) -> Catch {
    let mut c = Catch::default();
    let mut seed = 0;
    while c.tried < max {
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
    }
    c
}

/// `first_catch` on the model's world: `cfg`'s seeds under `opt`.
fn plant_catch(cfg: Config, opt: StreamOption, plant: Plant, max: u64) -> Catch {
    let world = |p: Plant| {
        let mut w = LeadWorld::<ModelPath>::new(cfg, opt);
        w.set_plant(p);
        Exec::new(w)
    };
    // A red seed leaves its world broken: the next seed starts a new one.
    let (mut planted, mut clean) = (world(plant), world(Plant::None));
    first_catch(max, |seed, with| {
        let e = if with { &mut planted } else { &mut clean };
        match catch_unwind(AssertUnwindSafe(|| run_lead_seed(e, seed))) {
            Ok(_) => Ok(()),
            Err(p) => {
                *e = world(if with { plant } else { Plant::None });
                Err(panic_text(p.as_ref()))
            }
        }
    })
}

/// `lead-plants --option O [--max N] [--only id,...] [--heal N]`: each
/// built plant on its configuration from seed 1 until a seed is red with it
/// and green without it, at most `max` seeds; then its scripted scenarios.
fn lead_plants(args: &[String]) -> ExitCode {
    let Some((oname, opt)) = option(args, "lead-plants") else { return ExitCode::from(2) };
    let max: u64 = flag(args, "--max").and_then(|m| m.parse().ok()).unwrap_or(200);
    let only: Vec<&str> = flag(args, "--only").map(|o| o.split(',').collect()).unwrap_or_default();
    let Some(heal) = heal_dial(args, "lead-plants") else { return ExitCode::from(2) };
    std::panic::set_hook(Box::new(|_| {}));
    let (mut seen, mut all) = (0, 0);
    for row in PLANTS.iter().filter(|r| Plant::BUILT.contains(&r.plant) && r.plant.applies(opt)) {
        if !only.is_empty() && !only.contains(&row.id) {
            continue;
        }
        all += 1;
        let mut line = format!("{} {}", row.id, row.breaks);
        let mut good = true;
        if !row.config.is_empty() {
            let Some(cfg) = config_healed(row.config, heal) else {
                println!("FAIL plant {}: its configuration {} is not built", row.id, row.config);
                continue;
            };
            let c = plant_catch(cfg, opt, row.plant, max);
            match c.first {
                None => {
                    good = false;
                    line.push_str(&format!(": NOT caught in {max} seeds of {}", row.config));
                }
                Some((seed, msg)) => {
                    let m = monitor_of(&msg);
                    let inside = row.monitors.contains(&m.as_str());
                    good &= inside;
                    line.push_str(&format!(" caught by {m} at seed {seed} of {}", row.config));
                    if !inside {
                        line.push_str(&format!(", OUTSIDE its row: {msg}"));
                    }
                }
            }
            if !c.skipped.is_empty() {
                let s: Vec<String> = c.skipped.iter().map(u64::to_string).collect();
                line.push_str(&format!(" (skipped, red without the plant: seed {})", s.join(", ")));
            }
        }
        for name in row.scenarios.iter().filter(|n| SCENARIOS.contains(n)) {
            match run_scenario(name, row.plant, opt) {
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
    let dial = if heal == Config::BASE.heal_ticks { String::new() } else { format!(", heal {heal}") };
    if seen == all {
        println!("ok lead plants {oname}: {seen} of {all} planted mistakes seen{dial}");
        ExitCode::SUCCESS
    } else {
        println!("FAILED lead plants {oname}: {seen} of {all} planted mistakes seen{dial}");
        ExitCode::from(1)
    }
}

/// `lead-path --option O`: the `call-behind` path's counts for one option.
fn lead_path(args: &[String]) -> ExitCode {
    let Some((oname, opt)) = option(args, "lead-path") else { return ExitCode::from(2) };
    std::panic::set_hook(Box::new(|_| {}));
    match catch_unwind(AssertUnwindSafe(|| call_behind(opt))) {
        Ok(Ok(b)) => {
            println!("path {oname} {}", b.line());
            println!("ok lead path");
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

fn line(seed: u64, o: Outcome) {
    println!("{seed} {} {:016x}", o.events, o.hash);
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("lead") => return lead(&args),
        Some("lead-plants") => return lead_plants(&args),
        Some("lead-scripts") => return lead_scripts(&args),
        Some("lead-path") => return lead_path(&args),
        Some("lead-sweep") => return lead_sweep(&args),
        Some("lead-cover") => return lead_cover(&args),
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
        // Skipped seeds do not use up the seeds a plant has.
        let c = first_catch(2, |seed, planted| if planted || seed < 50 { Err(String::new()) } else { Ok(()) });
        assert_eq!(c.first.map(|f| f.0), Some(50));
        assert_eq!(c.skipped.len(), 49);
    }
}
