//! What the modes share: the flags they read and how a panic is reported.

use sim::lead::{Config, StreamOption};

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
    if on && opt == StreamOption::Control {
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

/// The monitor a panic names: the word after `monitor: `, or the whole
/// message in brackets when it names none.
pub(crate) fn monitor_of(msg: &str) -> String {
    match msg.strip_prefix("monitor: ") {
        Some(rest) => rest.split(':').next().unwrap_or("").to_string(),
        None => format!("[{msg}]"),
    }
}

/// The stream option a mode needs: `kag-c0`, the one the kernel builds, or
/// its control `ka-c0`. There is no default.
pub(crate) fn option(args: &[String], mode: &str) -> Option<(String, StreamOption)> {
    let Some(name) = flag(args, "--option") else {
        eprintln!("sim-run {mode}: --option is required; there is no default option");
        return None;
    };
    let Some(opt) = StreamOption::parse(name) else {
        eprintln!("sim-run {mode}: the stream options are kag-c0 and its control ka-c0, not {name}");
        return None;
    };
    Some((name.to_string(), opt))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::kernel_events;
    use crate::sweep::lead;
    use crate::testing::{args, code};
    use std::panic::catch_unwind;
    use std::process::ExitCode;

    #[test]
    fn a_mode_takes_the_pick_and_its_control_and_no_other_option() {
        let two = code(ExitCode::from(2));
        assert_eq!(code(lead(&args(&["lead", "base", "1", "1"]))), two, "no default option");
        for name in ["ka-c1", "kbg-c0", "ka"] {
            assert_eq!(code(lead(&args(&["lead", "base", "1", "1", "--option", name]))), two, "{name}");
        }
        assert_eq!(option(&args(&["lead", "--option", "ka-c0"]), "lead").map(|o| o.1), Some(StreamOption::Control));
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
        let _ = lead(&args(&["lead", "base", "1", "1", "--option", "kag-c0", "--writes-only"]));
        let _ = kernel_events(&args(&["kernel-events"]));
        let _ = catch_unwind(|| std::panic::panic_any(OWN));
        drop(std::panic::take_hook());
        assert!(SEEN.load(Ordering::Relaxed), "a mode replaced the test binary's panic hook");
    }
}
