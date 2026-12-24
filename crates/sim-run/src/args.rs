//! What the modes share: the flags they read and how a panic is reported.

use std::process::ExitCode;

/// The text of a panic, from its payload.
pub(crate) fn panic_text(p: &(dyn std::any::Any + Send)) -> String {
    match (p.downcast_ref::<String>(), p.downcast_ref::<&str>()) {
        (Some(s), _) => s.clone(),
        (None, Some(s)) => (*s).to_string(),
        (None, None) => "a panic with no message".to_string(),
    }
}

/// Quiets the panic hook for a mode that catches a seed's or a table's
/// panic and reports it on its own line. A unit test keeps the test
/// binary's hook, which every test shares: a quiet one would hide the
/// message of any test that fails after it.
pub(crate) fn quiet_hook() {
    #[cfg(not(test))]
    std::panic::set_hook(Box::new(|_| {}));
}

/// The value after a flag such as `--off`.
pub(crate) fn flag<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).map(String::as_str)
}

/// The rule that `flag` switches off in the mode named, if the flag is given.
/// One with no id after it is refused: every rule would be on, and the green
/// run would read as a rule that does not bite.
pub(crate) fn rule_off(args: &[String], mode: &str, name: &str) -> Result<Option<&'static str>, ExitCode> {
    if !args.iter().any(|a| a == name) {
        return Ok(None);
    }
    match flag(args, name).filter(|id| !id.starts_with("--")) {
        Some(id) => Ok(Some(&*String::leak(id.to_string()))),
        None => {
            eprintln!("sim-run {mode}: {name} names one rule id");
            Err(ExitCode::from(2))
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::beside::beside;
    use crate::events::kernel_events;
    use crate::testing::args;
    use std::panic::catch_unwind;

    #[test]
    fn a_mode_run_in_a_test_leaves_the_panic_hook() {
        // The modes that catch a seed's or a table's panic quiet the hook in
        // the runner. In a test binary the hook is shared by every test, so
        // a quiet one would hide the message of any test that fails after
        // it.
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
        let _ = beside(&args(&["beside", "writes", "1", "1"]));
        let _ = kernel_events(&args(&["kernel-events"]));
        let _ = catch_unwind(|| std::panic::panic_any(OWN));
        drop(std::panic::take_hook());
        assert!(SEEN.load(Ordering::Relaxed), "a mode replaced the test binary's panic hook");
    }
}
