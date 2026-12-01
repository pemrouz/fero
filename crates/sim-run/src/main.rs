//! The native runner of the simulator.
//!
//! ```text
//! sim-run seeds <start> <count>          one line per seed: seed, events, trace hash
//! sim-run fresh <start> <count>          the same for the fresh-world scenario
//! sim-run time  <start> <count> <reps>   runs the seeds <reps> times; one line per repeat
//! sim-run lead <config> <start> <count> --option <O> [--plant <P>]
//!                                        the leader-path model: one line per seed,
//!                                        then `ok lead ...` or `FAIL lead ...`
//! sim-run lead-plants --option <O> [--max N] [--only id,...]
//!                                        each built planted mistake on its
//!                                        configuration, then its scenarios
//! sim-run lead-scripts --option <O>      each scripted scenario, clean and with
//!                                        each plant that names it
//! sim-run lead-path --option <O>         the `call-behind` path's counts
//! ```
//!
//! It needs no Node and folds nothing. The lines of `seeds` are what probe
//! P2's byte check compares with the WASM build's.
//!
//! `--option` names one stream option of models/call-stream, such as
//! `ka-c0`. It has no default.

use sim::exec::{Chaos, Exec, Outcome};
use sim::lead::{run_lead_seed, Config, Counters, LeadWorld, PathTally, Plant, StreamOption, PLANTS};
use sim::lead_monitor::Seen;
use sim::lead_path::ModelPath;
use sim::lead_script::{call_behind, scenario, SCENARIOS};
use sim::p2::{fresh, NoSink, P2World};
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
    let Some(cfg) = Config::named(name) else {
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
    for seed in start..start + count {
        match catch_unwind(AssertUnwindSafe(|| run_lead_seed(&mut exec, seed))) {
            Ok(o) => {
                line(seed, o);
                sum.add(&exec.world().counters);
                tally.add(&exec.world().tally());
                seen.add(&exec.world().seen());
                let w = &exec.world().order;
                order = (order.0 + w.after_definite, order.1 + w.after_unknown, order.2 + w.seen);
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
    println!("ok lead {name} {oname}: {count} seeds");
    ExitCode::SUCCESS
}

/// The monitor a panic names: the word after `monitor: `, or the whole
/// message in brackets when it names none.
fn monitor_of(msg: &str) -> String {
    match msg.strip_prefix("monitor: ") {
        Some(rest) => rest.split(':').next().unwrap_or("").to_string(),
        None => format!("[{msg}]"),
    }
}

/// The stream option a mode needs; there is no default. `lead-path` also
/// takes an option built for that path alone.
fn option(args: &[String], mode: &str) -> Option<(String, StreamOption)> {
    let Some(name) = flag(args, "--option") else {
        eprintln!("sim-run {mode}: --option is required; there is no default option");
        return None;
    };
    let built = |o: &StreamOption| if mode == "lead-path" { o.built_for_path() } else { o.built() };
    let Some(opt) = StreamOption::parse(name).filter(built) else {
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

/// `lead-plants --option O [--max N] [--only id,...]`: each built plant on
/// its configuration from seed 1 until a monitor fires, at most `max` seeds;
/// then its scripted scenarios.
fn lead_plants(args: &[String]) -> ExitCode {
    let Some((oname, opt)) = option(args, "lead-plants") else { return ExitCode::from(2) };
    let max: u64 = flag(args, "--max").and_then(|m| m.parse().ok()).unwrap_or(200);
    let only: Vec<&str> = flag(args, "--only").map(|o| o.split(',').collect()).unwrap_or_default();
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
            let Some(cfg) = Config::named(row.config) else {
                println!("FAIL plant {}: its configuration {} is not built", row.id, row.config);
                continue;
            };
            let mut caught = None;
            let mut exec = Exec::new(LeadWorld::<ModelPath>::new(cfg, opt));
            exec.world_mut().set_plant(row.plant);
            for seed in 1..=max {
                if let Err(p) = catch_unwind(AssertUnwindSafe(|| run_lead_seed(&mut exec, seed))) {
                    caught = Some((seed, panic_text(p.as_ref())));
                    break;
                }
            }
            match caught {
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
    if seen == all {
        println!("ok lead plants {oname}: {seen} of {all} planted mistakes seen");
        ExitCode::SUCCESS
    } else {
        println!("FAILED lead plants {oname}: {seen} of {all} planted mistakes seen");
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
