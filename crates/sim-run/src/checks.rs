//! Three checks that hunt nothing: `lead-path`, `lead-dial` and
//! `kernel-events`.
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

use crate::args::{
    flag, held_to_the_kernel, kernel_option, on_path, option, panic_text, path_dial, quiet_hook, Core, NOT_THE_KERNELS,
};
use sim::exec::Exec;
use sim::kernel_events::{Table, TABLES};
use sim::lead::{run_lead_seed, Config, LeadWorld};
use sim::lead_kernel::{door_steps, KernelPath};
use sim::lead_path::ModelPath;
use sim::lead_script::call_behind;
use sim::rng::mix;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::process::ExitCode;

/// `lead-path --option O [--path P]`: the `call-behind` path's counts for
/// one option. On the kernel's path the option is `kag-c0` or its control,
/// and the last line says so.
pub(crate) fn lead_path(args: &[String]) -> ExitCode {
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
pub(crate) fn lead_dial(args: &[String]) -> ExitCode {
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
pub(crate) fn kernel_events(args: &[String]) -> ExitCode {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{args, code};

    #[test]
    fn lead_path_refuses_the_writes_only_reading() {
        // The cost behind a call is read only with calls (stage D). The
        // mode once ignored the flag and ran with calls.
        let a = args(&["lead-path", "--option", "kag-c0", "--writes-only"]);
        assert_eq!(code(lead_path(&a)), code(ExitCode::from(2)));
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
}
