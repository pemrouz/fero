//! The native runner of the simulator.
//!
//! ```text
//! sim-run lead <config> <start> <count> --option <O> [--plant <P>] [--heal N] [--writes-only] [--path P]
//!                                        the leader-path model: one line per seed,
//!                                        then `ok lead ...` or `FAIL lead ...`
//! sim-run lead-plants --option <O> [--max N] [--only id,...] [--heal N] [--writes-only] [--path P]
//!                                        each built planted mistake on its
//!                                        configuration, then its scenarios;
//!                                        on the kernel's path each kernel
//!                                        plant, a part a process, then T4
//! sim-run kernel-plant <id> <part> --option kag-c0 [--writes-only] [--max N] [--heal N]
//!                                        one part of a kernel plant's row,
//!                                        as `lead-plants --path kernel` runs it
//! sim-run lead-scripts --option <O> [--writes-only] [--path P]
//!                                        each scripted scenario, clean and with
//!                                        each plant that names it
//! sim-run lead-scripts-read --option <O> <file>
//!                                        reads a `lead-scripts --path kernel` run
//!                                        with calls as the kernel's record does
//! sim-run lead-path --option <O> [--path P]
//!                                        the `call-behind` path's counts
//! sim-run lead-sweep --option <O> [--shard i/n] [--from S] [--count N] [--configs a,b] [--control] [--heal N] [--writes-only] [--path P]
//!                                        every configuration's seeds (one shard of
//!                                        them), then per configuration its counts
//! sim-run lead-cover --option <O> [--control] [--sweep-only] [--configs a,b] [--count N] [--writes-only] [--path P] <files...>
//!                                        sums lead-sweep's shard files, checks
//!                                        that each configuration has all its N
//!                                        seeds, and reads each of the page's
//!                                        coverage minima (`--sweep-only`: the
//!                                        sums alone, as for the deep sweep)
//! sim-run lead-dial --option <O> [--from S] [--count N] [--configs a,b]
//!                                        the table dial's check: each seed on the
//!                                        model's path with the dial on, then off
//! sim-run full <config> <start> <count> [--plant <id>] [--readers] [--every <n|off>] [--threads <T>]
//!                                        the full-stack world: one line per seed,
//!                                        then its `ok` line
//! sim-run kernel-events [--off <id>]     the kernel's event tables, one line each,
//!                                        then `ok kernel-events ...` or `FAIL ...`
//! ```
//!
//! It needs no Node and folds nothing. Each mode is written out at the head of
//! its module.
//!
//! `--option` names one stream option of models/call-stream, such as
//! `ka-c0`. It has no default.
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
//! with no call and no free list, and `lead-scripts` and `lead-plants` the
//! 21 stage-B plants. The control `ka-c0` is read only with calls, so it
//! is refused here. Without the flag nothing changes.
//!
//! `--path model|kernel` names the path each copy runs (the kernel's design,
//! 5.3): the model's own, the default, or the kernel driven through its
//! door. Without the flag nothing changes. `lead`, `lead-sweep`,
//! `lead-cover`, `lead-scripts` and `lead-plants` take the kernel's path;
//! on it a `lead-sweep` file says so in a `path <config> kernel` line, so
//! the two paths' files are never summed as one, and each mode's last line
//! ends `, kernel path`. On the kernel's path `lead-scripts` runs each
//! scenario with no plant only: the kernel's plants run their scripts in
//! `lead-plants`. `lead-path` takes the kernel's path too. The kernel
//! refuses an ask behind a live call `retry`, as the plain model does under
//! `kag-c0`, so a seed or a script with calls runs whole. The control
//! `ka-c0` runs on the kernel's path as well: its copies run with
//! `stream-numbers.16` switched off for the whole run, and take no kernel
//! plant (the switch holds one rule id).

mod args;
mod checks;
mod cover;
mod full;
mod kernel_plants;
mod plants;
mod scripts;
mod sweep;
#[cfg(test)]
mod testing;

use std::process::ExitCode;

pub(crate) fn usage() -> ExitCode {
    eprintln!(
        "usage: sim-run <mode> ..., a mode being lead, lead-plants, lead-scripts, lead-scripts-read, lead-path,\n\
         lead-sweep, lead-cover, lead-dial, kernel-events or full; the head of crates/sim-run/src/main.rs has each one's\n\
         arguments"
    );
    ExitCode::from(2)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("lead") => sweep::lead(&args),
        Some("lead-plants") => plants::lead_plants(&args),
        Some("kernel-plant") => kernel_plants::kernel_plant(&args),
        Some("lead-scripts") => scripts::lead_scripts(&args),
        Some("lead-scripts-read") => scripts::lead_scripts_read(&args),
        Some("lead-path") => checks::lead_path(&args),
        Some("lead-sweep") => sweep::lead_sweep(&args),
        Some("lead-cover") => cover::lead_cover(&args),
        Some("lead-dial") => checks::lead_dial(&args),
        Some("kernel-events") => checks::kernel_events(&args),
        Some("full") => full::full(&args),
        _ => usage(),
    }
}
