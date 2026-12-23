//! `lead-scripts`: the page's scripted scenarios, each with no plant. The
//! plants run their scripts in `lead-plants`, a process a part.

use crate::args::{option, panic_text, quiet_hook, reading, writes_only_dial};
use sim::lead::{Plant, StreamOption};
use sim::lead_kernel::KernelPath;
use sim::lead_script::{scenario, SCENARIOS, SCRIPTS_WRITES_ONLY};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::process::ExitCode;

/// Runs a scripted scenario: `Ok(Ok(what))` when it passed, `Ok(Err(why))` when it did not reach its point, `Err(message)`
/// when something panicked.
pub(crate) fn run_scenario(name: &str, plant: Plant, opt: StreamOption) -> Result<Result<String, String>, String> {
    match catch_unwind(AssertUnwindSafe(|| scenario::<KernelPath>(name, plant, opt))) {
        Ok(Ok(r)) => Ok(Ok(r.what)),
        Ok(Err(e)) => Ok(Err(e)),
        Err(p) => Err(panic_text(p.as_ref())),
    }
}

/// `lead-scripts --option O [--writes-only]`: every scenario with no plant;
/// with `--writes-only` the 10 of that reading, which make no call.
pub(crate) fn lead_scripts(args: &[String]) -> ExitCode {
    let Some((oname, opt)) = option(args, "lead-scripts") else { return ExitCode::from(2) };
    let Some(wo) = writes_only_dial(args, "lead-scripts", opt) else { return ExitCode::from(2) };
    quiet_hook();
    let names: &[&str] = if wo { &SCRIPTS_WRITES_ONLY } else { &SCENARIOS };
    let mut good = 0;
    for &name in names {
        match run_scenario(name, Plant::None, opt) {
            Ok(Ok(what)) => {
                good += 1;
                println!("scenario {name}: passes: {what}");
            }
            Ok(Err(why)) => println!("FAIL scenario {name}: {why}"),
            Err(msg) => println!("FAIL scenario {name}: {msg}"),
        }
    }
    let whole = good == names.len();
    println!("{} lead scripts {oname}: {good} of {}{}", if whole { "ok" } else { "FAILED" }, names.len(), reading(wo));
    if whole {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}
