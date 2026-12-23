//! `lead-scripts` and `lead-scripts-read`: the page's scripted scenarios.
//!
//! `lead-scripts-read` reads the lines of a `lead-scripts --path kernel`
//! run with calls, from a file. That run ends `FAILED lead scripts <O>: 20
//! of 21, kernel path` with exit 1, since `remove-add-write` needs the
//! free list (slice 3). This mode passes only when the file is exactly
//! that: 20 scripts pass, each of the page's but that one, the one `FAIL`
//! line is `remove-add-write`'s, holding the removed place back, and the
//! last line is that one. Then it ends `ok lead scripts-read ...`; else
//! `FAILED lead scripts-read ...` and exit 1.

use crate::args::{
    kernel_option, monitor_of, on_path, option, panic_text, path_dial, quiet_hook, reading, writes_only_dial, Core,
};
use sim::lead::{Plant, StreamOption, PLANTS};
use sim::lead_kernel::KernelPath;
use sim::lead_path::ModelPath;
use sim::lead_script::{scenario, SCENARIOS, SCRIPTS_WRITES_ONLY};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::process::ExitCode;

/// Runs a scripted scenario on the path named: `Ok(Ok(what))` when it
/// passed, `Ok(Err(why))` when it did not reach its point, `Err(message)`
/// when something panicked.
pub(crate) fn run_scenario(
    core: Core,
    name: &str,
    plant: Plant,
    opt: StreamOption,
) -> Result<Result<String, String>, String> {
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
/// path, with no plant; the kernel's plants run their scripts in
/// `lead-plants`, one process a part.
pub(crate) fn lead_scripts(args: &[String]) -> ExitCode {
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
pub(crate) fn lead_scripts_read(args: &[String]) -> ExitCode {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{args, code};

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
}
