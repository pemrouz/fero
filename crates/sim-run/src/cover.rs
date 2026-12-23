//! `lead-cover`: reads `lead-sweep`'s shard files back, sums them and holds them
//! to the page's minima, monitors, seeds and repeats.

use crate::args::{flag, on_path, option, path_dial, reading, writes_only_dial, Core};
use crate::scripts::run_scenario;
use crate::sweep::{repeats_read, Counted, REPEATS_WORDS};
use sim::lead::{Config, Plant, StreamOption, MINIMA, MINIMA_FREE_LIST, MINIMA_WRITES_ONLY};
use std::collections::BTreeMap;
use std::process::ExitCode;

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
pub(crate) fn lead_cover(args: &[String]) -> ExitCode {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sweep::repeats_line;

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
}
