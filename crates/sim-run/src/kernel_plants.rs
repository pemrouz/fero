//! The kernel's plants: `lead-plants --path kernel` and the parts it runs, a
//! process each, with `kernel-plant`.
//!
//! `lead-plants --path kernel` runs the kernel's plants, one row a rule id,
//! on `kag-c0`: with `--writes-only` `KERNEL_PLANTS`, the 30 ids of the
//! design's 4.1, and, with calls, `KERNEL_PLANTS_CALLS`, the 34 rows of the
//! page's record (the design's 4.2). `--only` names rule ids. Each part of
//! a row, a configuration's seeds or a script, runs in a process of its own
//! (`kernel-plant`) with the id switched off and `RULE_HIT_FILE` naming a
//! fresh file, so a part counts as caught only if its own process reached
//! the id's marker (the hit proof). A part is caught when its first panic
//! is a monitor of its row or a kernel fault naming an id its row names,
//! or, for `row-store.2`, when its minimum falls under its floor with the
//! id off and meets it with every rule on. A row is caught when every part
//! is; a row counted only if reached (`shape-rule.3`, and writes-only
//! `stream-numbers.8`) is "unproven" when no part reached it. The run ends
//! with T4: the ids caught of the rows it read, against 85 % of them
//! rounded up: 26 of 30 writes-only, 29 of 34 with calls.
//!
//! With calls it then runs the page's plants that switch nothing in the
//! kernel, the client's s01 and s02 and the world's s13, on the kernel's
//! path with every rule on: each by its own row on the page, in this
//! process, as the model's plants run, and `--only` takes their ids too.
//! It prints the count of the page's plants caught, of the 30 that can
//! run on the kernel: a plant on a switch is caught when every row that
//! carries it is. For the control `ka-c0` it runs s01 and s02 alone, and
//! no kernel plant: the control's one switch is in use.

use crate::args::{
    config_healed, flag, heal_dial, held_to_the_kernel, kernel_option, monitor_of, panic_text, quiet_hook, reading,
    writes_only_dial, Core, NOT_THE_KERNELS,
};
use crate::plants::plant_catch_by;
use crate::scripts::run_scenario;
use sim::exec::Exec;
use sim::lead::{
    cover_value, run_lead_seed, Config, KernelPlantRow, LeadWorld, Plant, PlantRow, StreamOption, KERNEL_PLANTS,
    KERNEL_PLANTS_CALLS, KERNEL_WORLD_PLANTS, MINIMA, PLANTS,
};
use sim::lead_kernel::{door_steps, KernelPath};
use sim::lead_script::SCENARIOS;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::process::{Command, ExitCode, Stdio};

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
pub(crate) fn kernel_plant(args: &[String]) -> ExitCode {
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
/// 4.2): 26 of the 30 writes-only rows, and 29 of the 34 rows with calls.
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
/// `KERNEL_PLANTS_CALLS` (the kernel's design, 4.1, 4.2), each of its parts
/// in a process of its own (`run_part`), then T4. With calls, then the
/// client's and the world's plants that apply (`KERNEL_WORLD_PLANTS`), each
/// in this process with every rule on (`world_plant`), and the count of the
/// page's plants caught. Under the control `ka-c0`: no kernel plant, and
/// those of the three that apply. `--only` names rule ids, and with calls
/// those plants' ids.
pub(crate) fn kernel_plants(args: &[String]) -> ExitCode {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plants::lead_plants;
    use crate::testing::{args, code};
    use sim::lead_kernel::BUILT as KERNEL_BUILT;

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
}
