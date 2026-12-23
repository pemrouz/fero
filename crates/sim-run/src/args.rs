//! What the modes share: the flags they read, the path they run on and how a
//! panic is reported.

use sim::lead::{Config, StreamOption};
use sim::lead_kernel::BUILT as KERNEL_BUILT;

/// The text of a panic, from its payload.
pub(crate) fn panic_text(p: &(dyn std::any::Any + Send)) -> String {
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
pub(crate) fn quiet_hook() {
    #[cfg(not(test))]
    std::panic::set_hook(Box::new(|_| {}));
}

/// The value after a flag such as `--option`.
pub(crate) fn flag<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).map(String::as_str)
}

/// The heal dial: `--heal N` calm ticks at the end of each seed, or the
/// page's 200 when the flag is not given. None, after a word on stderr, when
/// N is not a number above 0.
pub(crate) fn heal_dial(args: &[String], mode: &str) -> Option<u32> {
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
pub(crate) fn config_healed(name: &str, heal: u32, writes_only: bool) -> Option<Config> {
    Config::named(name).map(|c| Config { heal_ticks: heal, writes_only, ..c })
}

/// The writes-only switch: `--writes-only`. None, after a word on stderr,
/// with the control option, which is read only with calls.
pub(crate) fn writes_only_dial(args: &[String], mode: &str, opt: StreamOption) -> Option<bool> {
    let on = args.iter().any(|a| a == "--writes-only");
    if on && opt == StreamOption::CONTROL {
        eprintln!("sim-run {mode}: --writes-only runs no control: ka-c0 is read only with calls");
        return None;
    }
    Some(on)
}

/// The end of a mode's last line: `, writes-only` for that reading.
pub(crate) fn reading(writes_only: bool) -> &'static str {
    if writes_only {
        ", writes-only"
    } else {
        ""
    }
}

/// The path each copy runs (`--path`): the model's own, or the kernel's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Core {
    Model,
    Kernel,
}

/// The path dial: `--path model|kernel`, the model's when the flag is not
/// given. None, after a word on stderr, for any other word or none.
pub(crate) fn path_dial(args: &[String], mode: &str) -> Option<Core> {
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
pub(crate) fn on_path(core: Core) -> &'static str {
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
/// passed every test.
pub(crate) fn held_to_the_kernel<T>(core: Core, steps: impl Fn() -> u64, run: impl FnOnce() -> T) -> (T, bool) {
    let before = steps();
    let r = run();
    (r, core == Core::Model || steps() > before)
}

/// What a line says of a run named the kernel's that was not.
pub(crate) const NOT_THE_KERNELS: &str = "no step went through the kernel's door, so the run was not the kernel's";

/// The monitor a panic names: the word after `monitor: `, or the whole
/// message in brackets when it names none.
pub(crate) fn monitor_of(msg: &str) -> String {
    match msg.strip_prefix("monitor: ") {
        Some(rest) => rest.split(':').next().unwrap_or("").to_string(),
        None => format!("[{msg}]"),
    }
}

/// The stream option a mode needs; there is no default.
pub(crate) fn option(args: &[String], mode: &str) -> Option<(String, StreamOption)> {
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

/// The option of a run on the kernel's path that reads the page's record:
/// `kag-c0`, the one the kernel builds, or its control `ka-c0`. None,
/// after a word on stderr, for any other.
pub(crate) fn kernel_option(args: &[String], mode: &str) -> Option<(String, StreamOption)> {
    let (oname, opt) = option(args, mode)?;
    if opt != KERNEL_BUILT && opt != StreamOption::CONTROL {
        eprintln!("sim-run {mode}: the kernel's path runs kag-c0 and its control ka-c0, not {oname}");
        return None;
    }
    Some((oname, opt))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::{kernel_events, lead_path};
    use crate::cover::lead_cover;
    use crate::scripts::lead_scripts;
    use crate::sweep::{lead, lead_sweep};
    use crate::testing::{args, code};
    use sim::lead_kernel::{door_steps, KernelPath};
    use sim::lead_script::call_behind;
    use std::panic::catch_unwind;
    use std::process::ExitCode;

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
        // The cost behind a call is read on the kernel's path too, for the
        // option the kernel builds and for its control, and for no other.
        // (tests/kernel.rs reads the lines it prints, and runs the control
        // there, in a process of its own: under the control the path
        // switches a rule off, and the switch is one for every thread of
        // this test run.)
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
}
