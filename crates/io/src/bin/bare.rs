//! `bare`: one server and a stand-in main thread (spec/SHELL.md 2.2, "As
//! built at H6"), for `three.rs` and the thread hop (2.8).
//!
//! `bare <dir> <hosts> <me> [<project> [<resource>]]`: `hosts` is the
//! cluster's addresses with commas between, `me` this server's place
//! among them. The founding is these arguments (7.5's call 8 options stay
//! the empty object until H8). The main thread opens the resource and,
//! after each wake, takes until a take ends without kind 13 and hands in
//! one write for each call taken; it never turns without a wake (SHELL
//! 2.2, "H6's review fixes"). It prints, a line each: `dials threads <n>
//! ready <bytes>` first, the link threads and the most bytes of committed
//! entries a Raft `Ready` hands out that it runs with; `up <first chain>`
//! once open; `lead <group> <term>` and `follow <group>
//! <term>` when a copy starts or stops leading; `at <applied 0> <commit 0>
//! <applied 1> <commit 1>` at most every 100 ms when one moved. It stops
//! cleanly when its standard input ends, and prints `flow <batches>
//! <parts> <walks>` (`flow`'s counts as the kernel thread's last tick saw
//! them; 5.5, "PERF-11 on `bare` and `load`"), then `stopped <released>
//! blocks <n> pauses <journal>/<links>/<reader>/<tape> tape-lost <bytes>`
//! (5.5's counted block; the tape's bytes let go after a failed write,
//! 2.9, "As built at H7"),
//! with the hop's buckets first (`hop <count> <p50 ns> <p99 ns> <max ns>`,
//! then `buckets <i>:<count> ...`, and the same of the hand-ins alone,
//! `hands` and `hand-buckets`) when it timed them.
//!
//! Its test switches, read from the environment: `FERO_BARE_EARLY=1`, the
//! plant of the shell's one duty (`Durable` as the rows go out);
//! `FERO_BARE_FLUSH_MS=<ms>`, a disk whose every flush takes that long;
//! `FERO_BARE_LEASE_MS=<ms>`, a lease that long, touched each twentieth of
//! it (a restart after a kill waits out the rest of the dead holder's
//! lease, `dir-lease.6`: up to 10 s with the shell's dials);
//! `FERO_BARE_HOP=1`, each line call timed; `FERO_BARE_SPLIT=1`, with the
//! hop's, each call's time split into its parts and each step timed by
//! its input (spec/SHELL.md 2.8, "The hop's cuts, before H8"), printed
//! after the hop's lines as `split <set> ...` for all calls (`all`), the
//! p99 tail (`tail`) and the calls at or past 12 µs (`over`), each part's
//! sum in ns, then `slow ...`, the ten slowest calls, and `steps <input>
//! <count> <p50 ns> <p99 ns> <max ns>`; `FERO_BARE_LISTEN=1`, the
//! listen call on, whole rows, for the hop's fourth case;
//! `FERO_BARE_WAKE_US=<µs>`, the wake's window that long, 0 for none
//! (2.8, "The hop's cuts, before H8", cut 3);
//! `FERO_BARE_FAULT=<path>`, R11's plant (2.9, "As built at H7"): once
//! that file is there, the main thread makes a fresh point of resource
//! 1,000, never opened, which Node faults on, so the process writes its
//! tape and aborts with `kernel fault: <text>`;
//! `FERO_BARE_FAULT_HUB=<path>`: once that file is there, the main thread
//! hands in three bytes, no whole entry, which the line's hub faults on
//! under `group`, on the main thread itself (2.15, as built at HT5, pick
//! 6); `FERO_BARE_PANIC=<path>`:
//! once that file is there, the main thread starts a thread that panics,
//! and the shell's panic hook must abort the process; and
//! `FERO_BARE_PANIC_KERNEL=<path>`: once that file is there, the kernel
//! thread panics at its next tick outside any step, which is a kernel
//! fault as a step's is (2.9, "H7's review fixes");
//! `FERO_BARE_TAPE=off`, RT1's switch: the kernel thread's tape
//! records nothing (spec/SHELL.md 5.5, "RT1"); any other value is
//! refused;
//! `FERO_BARE_LEAD=<k>`, every group a copy gains handed to server `k` by
//! the transfer's test setting (spec/SHELL.md 5.5, "The server pins");
//! `FERO_BARE_ASKS=1`, each client ask timed inside the server from a line
//! `time` on the standard input on (`io::timing`), and printed before the
//! `stopped` line in the hop's form, `asks <count> <p50 ns> <p99 ns> <max
//! ns>` and `ask-buckets <i>:<count> ...`, 1 µs buckets, then `ask-refused
//! <n>`: only asks answered `done` are timed. It prints `timing` once a
//! `time` line has started the count, so a client that waits for that
//! line has every later ask timed (spec/SHELL.md 5.5, "The timing's
//! start, said");
//! `FERO_BARE_TLS=<dir>`, only in a build with the test feature
//! `tls-timing` (spec/SHELL.md 2.11, "`tls-timing`: the picks"): every
//! link under TLS, with the folder's `ca.pem`, `server.pem` and
//! `server.key`; a build without the feature stops with status 2;
//! `FERO_BARE_METER=1`, the meter (spec/SHELL.md 5.5, "PERF-09's look"):
//! the kernel thread and the journal thread count where their time goes
//! (`io::meter`), and each line `meter` on the standard input prints the
//! counts so far as one line, `meter at=<steady ns> <name>=<count> ...`,
//! then the published applied indexes and commits, `applied0=`,
//! `commit0=`, `applied1=` and `commit1=`; without the switch a `meter`
//! line prints nothing;
//! `FERO_BARE_DIALS=<name>=<value>,...`, the dials' runs (spec/SHELL.md
//! 5.5, "The dials: the picks"): `threads=<n>`, the link threads, 1, 2
//! or 4, and `ready=<bytes>`, the most bytes of committed entries one Raft
//! `Ready` hands out; any other name or value stops it with status 2;
//! `FERO_BARE_THREADS=one|group|shared` (spec/SHELL.md 2.15, as built at
//! HT4, pick 1; spec/SHARED.md picks 24 and 32), where the groups run,
//! `shared` when unset: every group on one kernel thread, a thread a group
//! beside the front, or at most `FERO_BARE_CORES=<T>` threads that the
//! groups share beside the front, one a processor this process may use
//! when unset; any other value, a T under 2, or a T with `one` or `group`
//! stops it with status 2.
//! `FERO_BARE_MORE=<name>[,<name>...]` opens those resources too, after
//! the first, in that order, under any setting.
//! Under `group` and `shared` it prints `seats <number> <k> <k>` once a
//! resource is open, its number and its groups' two threads, and the meter
//! prints a line a kernel thread, `meter thread=<k> group=<g> at=<ns> ...`,
//! each with its own counts and `records=<n>`, the change records its
//! groups applied, the journal's counts and the applied indexes and
//! commits on the front's (thread 0's) alone; under `one` the one line ends
//! `records=<n>` before them. The stop line's counts are summed over the
//! kernel threads.
//!
//! It installs the shell's panic hook: a panic on any thread but the
//! kernel thread aborts the process.

// Off Linux the crate is its start check alone (spec/SHELL.md 0, pick 2),
// so the binary only refuses `no-server-here`.
#[cfg(not(target_os = "linux"))]
fn main() {
    if let Err(r) = ::io::start::check() {
        r.stop()
    }
}

#[cfg(target_os = "linux")]
fn main() {
    linux::main();
}

#[cfg(target_os = "linux")]
mod linux {
    use std::io::{self, Read, Write};
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use std::thread;
    use std::time::Duration;

    use ::io::clock;
    use ::io::disk::{Disk, RealDisk, SlowFlush};
    use ::io::kthread::{self, Call, Loop};
    use ::io::meter::Meter;
    use ::io::room::Room;
    use ::io::server::{self, Hop, Opts, Server};
    use ::io::split::{self, Sums};
    use ::io::timing::AskTimes;
    use ::io::{journal, lease, links, sock, tape};

    /// The split's lines (spec/SHELL.md 2.8, "The hop's cuts, before H8"):
    /// the parts over all calls, the p99 tail (the calls at or past the
    /// p99's bucket) and the calls at or past the room, 12 µs; the slowest
    /// calls; each input's steps.
    fn say_split(h: &Hop, sums: &Sums, views: &[::io::hub::View]) {
        let tail = h.quantile(990_000).saturating_sub(Hop::WIDTH);
        say(&sums.from(0).line("all"));
        say(&sums.from(tail).line("tail"));
        say(&sums.from(12_000).line("over"));
        for p in sums.slowest() {
            say(&split::slow_line(p));
        }
        let times: Vec<_> = views.iter().filter_map(|v| v.steps.as_deref()).collect();
        for (name, t) in split::pooled(&times) {
            say(&format!(
                "steps {name} {} {} {} {}",
                t.count(),
                t.quantile(500_000),
                t.quantile(990_000),
                t.quantile(1_000_000)
            ));
        }
    }

    /// A test switch's value from the environment.
    fn switch(name: &str) -> Option<String> {
        std::env::var(name).ok().filter(|v| !v.is_empty())
    }

    /// The dials' switch (spec/SHELL.md 5.5, "The dials: the picks"):
    /// `threads=<n>` and `ready=<bytes>`, commas between, each at most
    /// once, read over the given dials; anything else is a refusal's text.
    fn dials(v: &str, links: &mut links::Dials, raft: &mut kernel::Dials) -> Result<(), String> {
        let (mut threads, mut ready) = (false, false);
        for part in v.split(',') {
            let Some((name, value)) = part.split_once('=') else {
                return Err(format!("`{part}` is not <name>=<value>"));
            };
            match name {
                "threads" if !threads => {
                    threads = true;
                    links.threads = match value {
                        "1" => 1,
                        "2" => 2,
                        "4" => 4,
                        _ => return Err(format!("threads is 1, 2 or 4, not `{value}`")),
                    };
                }
                "ready" if !ready => {
                    ready = true;
                    raft.committed_per_ready = match value.parse::<u64>() {
                        Ok(n) if n > 0 => n,
                        _ => return Err(format!("ready is a count of bytes above 0, not `{value}`")),
                    };
                }
                "threads" | "ready" => return Err(format!("{name} is named twice")),
                _ => return Err(format!("no dial `{name}`: threads or ready")),
            }
        }
        Ok(())
    }

    /// Writes one line and flushes it; a line the parent no longer reads is
    /// lost.
    fn say(line: &str) {
        let mut out = io::stdout().lock();
        let _ = writeln!(out, "{line}");
        let _ = out.flush();
    }

    fn usage() -> ! {
        let _ = writeln!(io::stderr(), "usage: bare <dir> <hosts> <me> [<project> [<resource>]]");
        std::process::exit(2)
    }

    pub fn main() {
        server::panic_hook();
        let args: Vec<String> = std::env::args().skip(1).collect();
        if args.len() < 3 {
            usage();
        }
        let dir = PathBuf::from(&args[0]);
        let hosts: Vec<String> = args[1].split(',').map(String::from).collect();
        let Ok(me) = args[2].parse::<usize>() else { usage() };
        let project = args.get(3).cloned().unwrap_or_else(|| "shop".into());
        let resource = args.get(4).cloned().unwrap_or_else(|| "orders".into());
        let disk: Arc<dyn Disk> = match switch("FERO_BARE_FLUSH_MS").and_then(|v| v.parse().ok()) {
            Some(ms) => Arc::new(SlowFlush { ms }),
            None => Arc::new(RealDisk),
        };
        let hop = switch("FERO_BARE_HOP").is_some();
        let split = hop && switch("FERO_BARE_SPLIT").is_some();
        let mut fault = switch("FERO_BARE_FAULT").map(PathBuf::from);
        let mut fault_hub = switch("FERO_BARE_FAULT_HUB").map(PathBuf::from);
        let mut panic_other = switch("FERO_BARE_PANIC").map(PathBuf::from);
        let mut panic_kernel = switch("FERO_BARE_PANIC_KERNEL").map(PathBuf::from);
        let asks = switch("FERO_BARE_ASKS").is_some().then(|| Arc::new(AskTimes::default()));
        let meter = switch("FERO_BARE_METER").is_some().then(|| Arc::new(Meter::default()));
        let threads = match switch("FERO_BARE_THREADS").as_deref() {
            None | Some("shared") => tape::Threads::shared(),
            Some("group") => tape::Threads::Group,
            Some("one") => tape::Threads::One,
            Some(v) => {
                let _ = writeln!(io::stderr(), "bare: FERO_BARE_THREADS is `one`, `group` or `shared`, not `{v}`");
                std::process::exit(2)
            }
        };
        let threads = match (switch("FERO_BARE_CORES"), threads) {
            (None, t) => t,
            (Some(v), tape::Threads::Shared(_)) => match v.parse() {
                Ok(t @ 2..) => tape::Threads::Shared(t),
                _ => {
                    let _ = writeln!(io::stderr(), "bare: FERO_BARE_CORES is a number, 2 or more, not `{v}`");
                    std::process::exit(2)
                }
            },
            (Some(_), _) => {
                let _ = writeln!(
                    io::stderr(),
                    "bare: FERO_BARE_CORES is for shared threads, not FERO_BARE_THREADS=one or group"
                );
                std::process::exit(2)
            }
        };
        let tape_off = match switch("FERO_BARE_TAPE").as_deref() {
            None => false,
            Some("off") => true,
            Some(v) => {
                let _ = writeln!(io::stderr(), "bare: FERO_BARE_TAPE is `off` or unset, not `{v}`");
                std::process::exit(2)
            }
        };
        // `tls-timing`'s keys (spec/SHELL.md 2.11): a build without the
        // feature refuses the switch rather than run plain.
        let tls = switch("FERO_BARE_TLS").map(|d| match sock::Keys::read(&RealDisk, Path::new(&d), true) {
            Ok(k) => k,
            Err(e) => {
                let _ = writeln!(io::stderr(), "bare: FERO_BARE_TLS: {e}");
                std::process::exit(2)
            }
        });
        let mut link_dials = links::Dials::default();
        let mut raft = kernel::Dials {
            transfer: switch("FERO_BARE_LEAD")
                .and_then(|v| v.parse::<u32>().ok())
                .map(|k| (kernel::Dials::EVERY_GROUP, k)),
            ..kernel::Dials::default()
        };
        if let Some(v) = switch("FERO_BARE_DIALS") {
            if let Err(e) = dials(&v, &mut link_dials, &mut raft) {
                let _ = writeln!(io::stderr(), "bare: FERO_BARE_DIALS: {e}");
                std::process::exit(2)
            }
        }
        // What the dials' runs read back (spec/SHELL.md 5.5, "The dials:
        // the picks"): the values this server runs with, switch or none.
        say(&format!("dials threads {} ready {}", link_dials.threads, raft.committed_per_ready));
        let opts = Opts {
            project,
            hosts,
            me,
            dir,
            disk,
            lease: switch("FERO_BARE_LEASE_MS").and_then(|v| v.parse::<u64>().ok()).map_or(lease::Dials::SHELL, |ms| {
                let lease_ns = ms * 1_000_000;
                lease::Dials { lease_ns, touch_ns: lease_ns / 20, poll_ns: lease_ns / 60 }
            }),
            journal: journal::Dials::SHELL,
            links: link_dials,
            raft,
            flow: kernel::flow::Dials::default(),
            run: Loop {
                after_wake_ns: switch("FERO_BARE_WAKE_US")
                    .and_then(|v| v.parse::<u64>().ok())
                    .map_or(Loop::SHELL.after_wake_ns, |us| us * 1_000),
                ..Loop::SHELL
            },
            tape: tape::Dials::SHELL,
            wake: Some(kthread::unpark(thread::current())),
            on_lost: lease::stop_process(),
            halt: server::stop_process(),
            early: switch("FERO_BARE_EARLY").is_some(),
            asks: asks.clone(),
            tape_off,
            split,
            tls,
            meter: meter.clone(),
            threads,
        };
        let s = match Server::start(opts) {
            Ok(s) => s,
            Err(server::Error::Refused(r)) => r.stop(),
        };
        // The standard input's end is the clean stop; a line `time` starts
        // the asks' timing.
        let stop = Arc::new(AtomicBool::new(false));
        let main = thread::current();
        let st = Arc::clone(&stop);
        let timer = asks.clone();
        let stats = Arc::clone(s.stats());
        // The kernel threads' views, as the meter reads them: a group's
        // thread is made at its open, so the view is taken again after it.
        let views = Arc::new(Mutex::new(s.views()));
        let seen = Arc::clone(&views);
        let grouped = threads != tape::Threads::One;
        thread::spawn(move || {
            // Read in small pieces, a line kept to its first 16 bytes, so
            // input with no line end costs no room.
            let mut sink = [0u8; 256];
            let mut line = Vec::with_capacity(16);
            while let Ok(n) = io::stdin().read(&mut sink) {
                if n == 0 {
                    break;
                }
                for &b in &sink[..n] {
                    if b == b'\n' {
                        if line.trim_ascii() == b"time" {
                            if let Some(t) = &timer {
                                t.start();
                                say("timing");
                            }
                        }
                        if line.trim_ascii() == b"meter" && meter.is_some() {
                            let at = clock::steady_ns();
                            let vs = seen.lock().map(|v| v.clone()).unwrap_or_default();
                            for v in &vs {
                                let Some(m) = &v.meter else { continue };
                                let thread = grouped.then_some((v.thread, v.group.as_str()));
                                let mut l = m.line_of(thread, at);
                                l.push_str(&format!(" records={}", v.stats.records.load(Ordering::Acquire)));
                                if v.thread == 0 {
                                    for g in 0..2 {
                                        let applied = stats.applied[g].load(Ordering::Acquire);
                                        let commit = stats.commit[g].load(Ordering::Acquire);
                                        l.push_str(&format!(" applied{g}={applied} commit{g}={commit}"));
                                    }
                                }
                                say(&l);
                            }
                        }
                        line.clear();
                    } else if line.len() < 16 {
                        line.push(b);
                    }
                }
            }
            st.store(true, Ordering::Release);
            main.unpark();
        });
        let opened = s.call(Call::Open { name: resource, options: vec![8, 0] });
        let mut numbers = vec![opened.line];
        for name in switch("FERO_BARE_MORE").iter().flat_map(|v| v.split(',')) {
            numbers.push(s.call(Call::Open { name: name.into(), options: vec![8, 0] }).line);
        }
        if let Ok(mut v) = views.lock() {
            *v = s.views();
        }
        if switch("FERO_BARE_LISTEN").is_some() {
            // Call 7 on resource `opened.line`, whole rows: a count of 0
            // fields (kind 12 reads its count; an empty list does not read).
            let _ = s.call(Call::Listen { resource: opened.line, on: true, fields: vec![0] });
        }
        for &n in numbers.iter().filter(|_| grouped) {
            if let Some([home, other]) = s.seats(n) {
                say(&format!("seats {n} {home} {other}"));
            }
        }
        say(&format!("up {}", s.first_chain()));
        // A take's room: the main thread's 1 MiB (server/main.ts). A reopen's
        // notices past it come in parts (SHELL 2.8, "A resource's notices
        // told in parts").
        let mut room = Room::new(1 << 20);
        let mut timed = hop.then(|| Hop { split: split.then(Box::default), ..Hop::default() });
        let mut leads = [false; 2];
        let mut at = [0u64; 4];
        let mut said_at = 0;
        while !stop.load(Ordering::Acquire) {
            // A turn only after a wake (SHELL 2.2, "H6's review fixes"): the
            // count is read before each park, so an unpark left by a line
            // call's answer is no turn. The 100 ms is for the lines below
            // and the stop, never a turn.
            let woke = s.wait_wake(Duration::from_millis(100));
            if fault.as_deref().is_some_and(Path::exists) {
                // The plant, once: a call with no answer, since the
                // process stops at it.
                fault = None;
                s.post(Call::Fresh { resource: 1_000 });
            }
            if fault_hub.as_deref().is_some_and(Path::exists) {
                fault_hub = None;
                let _ = s.call(Call::HandIn(vec![0; 3]));
            }
            if panic_other.as_deref().is_some_and(Path::exists) {
                // The plant, once: a thread that is not the kernel thread
                // panics, and the hook stops the process.
                panic_other = None;
                let _ = thread::Builder::new().name("fero-bare-panic".into()).spawn(|| panic!("a planted panic"));
            }
            if panic_kernel.as_deref().is_some_and(Path::exists) {
                panic_kernel = None;
                s.stats().plant.store(true, Ordering::Release);
            }
            if woke {
                let _ = s.turn(&mut room, timed.as_mut());
            }
            let st = s.stats();
            for (g, was) in leads.iter_mut().enumerate() {
                let now = st.leads[g].load(Ordering::Acquire);
                if now != *was {
                    *was = now;
                    let term = st.term[g].load(Ordering::Acquire);
                    say(&format!("{} {g} {term}", if now { "lead" } else { "follow" }));
                }
            }
            let now = [
                st.applied[0].load(Ordering::Acquire),
                st.commit[0].load(Ordering::Acquire),
                st.applied[1].load(Ordering::Acquire),
                st.commit[1].load(Ordering::Acquire),
            ];
            let t = clock::steady_ns();
            if now != at && t >= said_at + 100_000_000 {
                at = now;
                said_at = t;
                say(&format!("at {} {} {} {}", now[0], now[1], now[2], now[3]));
            }
        }
        if let Some(h) = &timed {
            for (name, h, buckets) in [("hop", h.clone(), "buckets"), ("hands", h.hand_ins(), "hand-buckets")] {
                say(&format!(
                    "{name} {} {} {} {}",
                    h.count(),
                    h.quantile(500_000),
                    h.quantile(990_000),
                    h.quantile(1_000_000)
                ));
                let mut line = String::from(buckets);
                for (i, c) in h.buckets.iter().enumerate().filter(|(_, c)| **c > 0) {
                    line.push_str(&format!(" {i}:{c}"));
                }
                say(&line);
            }
            if let Some(sums) = h.split.as_deref() {
                say_split(h, sums, &s.views());
            }
        }
        if let Some(t) = &asks {
            say(&format!(
                "asks {} {} {} {}",
                t.count(),
                t.quantile(500_000),
                t.quantile(990_000),
                t.quantile(1_000_000)
            ));
            let mut line = String::from("ask-buckets");
            for (i, c) in t.counts().iter().enumerate().filter(|(_, c)| **c > 0) {
                line.push_str(&format!(" {i}:{c}"));
            }
            say(&line);
            say(&format!("ask-refused {}", t.refusals()));
        }
        // Each count summed over the kernel threads (pick 15).
        let all = s.views();
        let sum = |f: &dyn Fn(&kthread::Stats) -> u64| all.iter().map(|v| f(&v.stats)).sum::<u64>();
        let flow: Vec<String> = (0..3).map(|i| sum(&|st| st.flow[i].load(Ordering::Acquire)).to_string()).collect();
        say(&format!("flow {}", flow.join(" ")));
        let tape = Arc::clone(s.tape_counts());
        let released = s.stop();
        let pauses: Vec<String> = (0..4).map(|i| sum(&|st| st.pauses[i].load(Ordering::Acquire)).to_string()).collect();
        say(&format!(
            "stopped {released} blocks {} pauses {} tape-lost {}",
            sum(&|st| st.blocks.load(Ordering::Acquire)),
            pauses.join("/"),
            tape.lost.load(Ordering::Acquire)
        ));
    }

    #[cfg(test)]
    mod tests {
        use super::{dials, links};

        fn read(v: &str) -> Result<(u32, u64), String> {
            let (mut l, mut r) = (links::Dials::default(), kernel::Dials::default());
            dials(v, &mut l, &mut r).map(|()| (l.threads, r.committed_per_ready))
        }

        #[test]
        fn the_dials_switch_sets_only_what_it_names() {
            let first = (links::Dials::default().threads, kernel::Dials::default().committed_per_ready);
            assert_eq!(read("threads=4"), Ok((4, first.1)));
            assert_eq!(read("ready=16384"), Ok((first.0, 16384)));
            assert_eq!(read("threads=1,ready=1048576"), Ok((1, 1 << 20)));
        }

        #[test]
        fn the_dials_switch_refuses_what_it_does_not_know() {
            for bad in ["threads=3", "threads=0", "ready=0", "ready=x", "spin=5", "threads", "threads=2,threads=4", ""]
            {
                assert!(read(bad).is_err(), "{bad} was taken");
            }
        }
    }
}
