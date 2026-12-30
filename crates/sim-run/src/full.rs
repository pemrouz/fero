//! `full`: seeds of the full-stack world under the Rust driver.

use crate::args::{flag, panic_text, quiet_hook, rule_off};
use sim::exec::Exec;
use sim::full::{Form, FullConfig, FullWorld, Setting};
use sim::full_client::{run_full_seed, Driver};
use sim::full_root::{Dials, Reach};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::process::ExitCode;
use std::time::Instant;

/// `full <config> <start> <count> [--plant <id>] [--readers] [--every
/// <n|off>] [--threads one|group|shared2|shared3|shared4] [--form world|io]
/// [--may-fail <monitors>]`: seeds of the full-stack world
/// (server/DESIGN.md 2.1) under the Rust driver. `--threads` is how a
/// server's groups sit on its kernel threads, `group` unless given
/// (spec/SHELL.md 2.15); `one` is one Node a server. `--form` is how a
/// Node is given its hosts, the world's unless given (`sim::full::Form`).
/// With `--may-fail`, a seed red by that monitor is counted, not printed,
/// and the run goes on; several go with commas, and one may name the start
/// of its text after a colon (`finish,voters: at the end`). `--every` is the
/// tapes' digest spacing, 1 unless given, `off` for tapes that record
/// nothing (spec/RECORDER.md 5.1); the seed lines move with it, as they
/// fold the tapes (2.7). `--owed` gives a shared root the two answers `io`
/// owes (spec/DISK.md 5.1, *Found*). One seed line each, `<config> <seed> <events>
/// <hash> heal <n>` and the chaos drawn, then [`full_ok`]'s line; a red
/// seed stops the run with [`full_red`]'s line, which names the tick it
/// reached. On its error stream: the sums, and the Rust half's share of the
/// drain (7.1 risk 1), provisional on any box but the quiet machine:
/// outside steps and Node steps a seed, and native time a seed.
pub(crate) fn full(args: &[String]) -> ExitCode {
    let num = |i: usize| args.get(i).and_then(|s| s.parse::<u64>().ok());
    let (Some(name), Some(start), Some(count)) = (args.get(1), num(2), num(3)) else {
        eprintln!("usage: sim-run full <config> <start> <count> [--plant <id>] [--readers] [--every <n|off>] [--threads one|group|shared2|shared3|shared4] [--form world|io] [--owed] [--may-fail <monitors>]");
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
        let names: Vec<&str> = FullConfig::ALL.iter().map(|c| c.name).collect();
        eprintln!("sim-run full: no configuration {name}; there are {names:?}");
        return ExitCode::from(2);
    };
    let Some(threads) = Setting::named(flag(args, "--threads").unwrap_or("group")) else {
        eprintln!("sim-run full: --threads is one, group, or shared2 to shared4");
        return ExitCode::from(2);
    };
    let Some(form) = Form::named(flag(args, "--form").unwrap_or("world")) else {
        eprintln!("sim-run full: --form is world or io");
        return ExitCode::from(2);
    };
    // Each piece a monitor's name, or its name and the start of its text.
    let may_fail: Vec<String> = flag(args, "--may-fail")
        .map(|m| m.split(',').map(|p| format!("monitor: {p}{}", if p.contains(':') { "" } else { ":" })).collect())
        .unwrap_or_default();
    let plant = match rule_off(args, "full", "--plant") {
        Ok(plant) => plant,
        Err(refused) => return refused,
    };
    let readers = args.iter().any(|a| a == "--readers");
    let dials = Dials { owed: args.iter().any(|a| a == "--owed"), ..Dials::default() };
    quiet_hook();
    let new = || {
        let mut w = FullWorld::new(cfg);
        w.set_threads(threads);
        w.machines.form = form;
        w.set_plant(plant);
        w.set_root_dials(dials);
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
    let mut reach = Reach::default();
    let mut failed = 0u64;
    let started = Instant::now();
    for seed in start..start + count {
        let ran = catch_unwind(AssertUnwindSafe(|| run_full_seed(&mut exec, &mut d, seed)));
        for (what, n) in exec.world().reach() {
            *reach.entry(what).or_default() += n;
        }
        match ran {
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
                let text = panic_text(p.as_ref());
                if !may_fail.iter().any(|m| text.starts_with(m.as_str())) {
                    println!("{}", full_red(name, seed, exec.now(), &text));
                    return ExitCode::from(1);
                }
                failed += 1;
                // A red seed may leave its world part way: the next starts on new ones.
                (exec, d) = new();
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
    // spec/SHELL.md 2.15, the codes by number here.
    let codes: Vec<String> = refused.iter().map(|(code, n)| format!("{code} {n}")).collect();
    eprintln!("refused {name}: {}", codes.join(", "));
    let forms: Vec<String> = (1..hands.len()).map(|f| format!("{f} {}", hands[f])).collect();
    eprintln!("handoffs {name}: {}", forms.join(", "));
    if cfg.changes.shared() {
        // spec/DISK.md 5.1, *Reach*.
        eprintln!("reach {name}: {reach:?}");
    }
    if let Some(m) = flag(args, "--may-fail") {
        eprintln!("may fail {name}: {failed} of {count} seeds red by {m}");
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{args, code};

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
}
