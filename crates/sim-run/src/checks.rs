//! Two checks that hunt nothing: `lead-path` and `kernel-events`.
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

use crate::args::{flag, option, panic_text, quiet_hook};
use sim::kernel_events::{Table, TABLES};
use sim::lead_kernel::KernelPath;
use sim::lead_script::call_behind;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::process::ExitCode;

/// `lead-path --option O`: the `call-behind` path's counts for one option.
pub(crate) fn lead_path(args: &[String]) -> ExitCode {
    let Some((oname, opt)) = option(args, "lead-path") else { return ExitCode::from(2) };
    if args.iter().any(|a| a == "--writes-only") {
        eprintln!("sim-run lead-path: --writes-only has no form here: the cost behind a call is read with calls");
        return ExitCode::from(2);
    }
    quiet_hook();
    match catch_unwind(AssertUnwindSafe(|| call_behind::<KernelPath>(opt))) {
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

/// One event table's run: `Ok` when it is green, else what went wrong or
/// the text of its panic.
fn table_run(t: &Table, off: Option<&str>) -> Result<(), String> {
    match catch_unwind(AssertUnwindSafe(|| sim::kernel_events::run(t, off))) {
        Ok(r) => r,
        Err(p) => Err(panic_text(p.as_ref())),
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
}
