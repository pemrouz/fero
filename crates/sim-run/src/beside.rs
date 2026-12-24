//! `beside`: seeds of the kernel held to the plain model, step by step
//! (`sim::beside`).

use crate::args::{flag, panic_text, quiet_hook};
use sim::beside::{run, Kind, Seen, With, KINDS};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::process::ExitCode;

/// `beside <kind> <start> <count> [--off <id>] [--control]`: one line a
/// seed, `<kind> <seed> <steps> <hash>`, then `ok beside ...`. A seed where
/// the two part stops the run with its `FAIL` line, which says at which step
/// and what differs. `--off` switches one of the kernel's rules off, which a
/// seed can then find; `--control` runs both without the refusal `retry`.
pub(crate) fn beside(args: &[String]) -> ExitCode {
    let num = |i: usize| args.get(i).and_then(|s| s.parse::<u64>().ok());
    let (Some(name), Some(start), Some(count)) = (args.get(1), num(2), num(3)) else {
        eprintln!("usage: sim-run beside <kind> <start> <count> [--off <id>] [--control]");
        return ExitCode::from(2);
    };
    let Some(kind) = Kind::named(name) else {
        eprintln!("sim-run beside: no kind {name}; there are {:?}", KINDS.map(|k| k.name));
        return ExitCode::from(2);
    };
    let off: Option<&'static str> = flag(args, "--off").map(|id| &*String::leak(id.to_string()));
    let with = With { off, control: args.iter().any(|a| a == "--control") };
    quiet_hook();
    for seed in start..start + count {
        // A new list each seed: what the runs must see is the tests' matter.
        match catch_unwind(AssertUnwindSafe(|| run(kind, seed, with, &mut Seen::default()))) {
            Ok(hash) => println!("{name} {seed} {} {hash:016x}", kind.steps),
            Err(p) => {
                println!("FAIL beside {name} seed {seed}: {}", panic_text(p.as_ref()));
                return ExitCode::from(1);
            }
        }
    }
    println!("ok beside {name}: {count} seeds");
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{args, code};

    #[test]
    fn beside_refuses_a_kind_it_does_not_hold_and_runs_one_it_does() {
        let two = code(ExitCode::from(2));
        assert_eq!(code(beside(&args(&["beside", "base", "1", "1"]))), two);
        assert_eq!(code(beside(&args(&["beside", "writes", "1"]))), two);
        assert_eq!(code(beside(&args(&["beside", "writes", "1", "2"]))), code(ExitCode::SUCCESS));
    }
}
