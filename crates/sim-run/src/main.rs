//! The native runner of the simulator.
//!
//! ```text
//! sim-run lead <config> <start> <count> --option <O> [--plant <P>] [--heal N] [--writes-only]
//!                                        the leader-path world: one line per seed,
//!                                        then `ok lead ...` or `FAIL lead ...`
//! sim-run lead-plants --option <O> [--max N] [--only id,...] [--heal N] [--writes-only]
//!                                        each planted mistake on its
//!                                        configurations and scripts, a part a
//!                                        process, then T4
//! sim-run kernel-plant <id> <part> --option kag-c0 [--writes-only] [--max N] [--heal N]
//!                                        one part of a kernel plant's row,
//!                                        as `lead-plants` runs it
//! sim-run lead-scripts --option <O> [--writes-only]
//!                                        each scripted scenario
//! sim-run lead-path --option <O>         the `call-behind` path's counts
//! sim-run lead-sweep --option <O> [--shard i/n] [--from S] [--count N] [--configs a,b] [--control] [--heal N] [--writes-only]
//!                                        every configuration's seeds (one shard of
//!                                        them), then per configuration its counts
//! sim-run lead-cover --option <O> [--control] [--sweep-only] [--configs a,b] [--count N] [--writes-only] <files...>
//!                                        sums lead-sweep's shard files, checks
//!                                        that each configuration has all its N
//!                                        seeds, and reads each of the page's
//!                                        coverage minima (`--sweep-only`: the
//!                                        sums alone, as for the deep sweep)
//! sim-run full <config> <start> <count> [--plant <id>] [--readers] [--every <n|off>] [--threads <T>]
//!                                        the full-stack world: one line per seed,
//!                                        then its `ok` line
//! sim-run beside <kind> <start> <count> [--off <id>] [--control]
//!                                        the kernel beside the plain model: one
//!                                        line per seed, then its `ok` line
//! sim-run kernel-events [--off <id>]     the kernel's event tables, one line each,
//!                                        then `ok kernel-events ...` or `FAIL ...`
//! ```
//!
//! It needs no Node and folds nothing. Each mode is written out at the head of
//! its module.
//!
//! `--option` names a stream option of models/call-stream: `kag-c0`, the one
//! the kernel builds, or its control `ka-c0`. It has no default. The control
//! runs with `stream-numbers.16` switched off for the whole run, so it takes
//! no kernel plant (the switch holds one rule id).
//!
//! `--heal N` is the end-of-seed heal: at most N calm ticks until every ask
//! has its last answer. Its default is the page's 200. It is a dial for a
//! recorded run, never a new default.
//!
//! `--writes-only` runs the page's writes-only reading (models/leader-path,
//! "Stage B: writes-only"): each call a configuration draws is made a
//! whole-row set, and server code is off. A client still makes every draw,
//! and server code draws as it does in the heal, so a seed changes only
//! where it drew a call. `lead-cover` then reads the 19
//! minima and the monitors of that reading, `lead-scripts` the 10 scripts
//! with no call, and `lead-plants` the 30 rows of that reading. The control
//! `ka-c0` is read only with calls, so it is refused here. Without the flag
//! nothing changes.

mod args;
mod beside;
mod checks;
mod cover;
mod full;
mod kernel_plants;
mod plants;
mod scripts;
mod seeds;
mod sweep;
#[cfg(test)]
mod testing;

use std::process::ExitCode;

pub(crate) fn usage() -> ExitCode {
    eprintln!(
        "usage: sim-run <mode> ..., a mode being lead, lead-plants, lead-scripts, lead-path, lead-sweep,\n\
         lead-cover, beside, kernel-events or full; the head of crates/sim-run/src/main.rs has each one's\n\
         arguments"
    );
    ExitCode::from(2)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("lead") => sweep::lead(&args),
        Some("lead-plants") => kernel_plants::lead_plants(&args),
        Some("kernel-plant") => kernel_plants::kernel_plant(&args),
        Some("lead-scripts") => scripts::lead_scripts(&args),
        Some("lead-path") => checks::lead_path(&args),
        Some("lead-sweep") => sweep::lead_sweep(&args),
        Some("lead-cover") => cover::lead_cover(&args),
        Some("beside") => beside::beside(&args),
        Some("kernel-events") => checks::kernel_events(&args),
        Some("full") => full::full(&args),
        _ => usage(),
    }
}
