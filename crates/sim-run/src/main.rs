//! The native runner of the simulator.
//!
//! ```text
//! sim-run beside <kind> <start> <count> [--off <id>]
//!                                        the kernel beside the plain model: one
//!                                        line per seed, then its `ok` line
//! sim-run full <config> <start> <count> [--plant <id>] [--readers] [--every <n|off>] [--threads <T>]
//!              [--form world|io] [--may-fail <monitors>]
//!                                        the full-stack world: one line per seed,
//!                                        then its `ok` line
//! sim-run kernel-events [--off <id>]     the kernel's event tables, one line each,
//!                                        then `ok kernel-events ...` or `FAIL ...`
//! ```
//!
//! It needs no Node and folds nothing. Each mode is written out at the head of
//! its module.

mod args;
mod beside;
mod events;
mod full;
#[cfg(test)]
mod testing;

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("beside") => beside::beside(&args),
        Some("full") => full::full(&args),
        Some("kernel-events") => events::kernel_events(&args),
        _ => {
            eprintln!(
                "usage: sim-run <mode> ..., a mode being beside, full or kernel-events; the head of\n\
                 crates/sim-run/src/main.rs has each one's arguments"
            );
            ExitCode::from(2)
        }
    }
}
