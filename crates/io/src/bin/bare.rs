//! `bare`: one server and a stand-in main thread (spec/SHELL.md 2.2, "As
//! built at H6"), for `three.rs` and the thread hop (2.8).
//!
//! `bare <dir> <hosts> <me> [<project> [<resource>]]`: `hosts` is the
//! cluster's addresses with commas between, `me` this server's place
//! among them. The founding is these arguments (7.5's call 8 options stay
//! the empty object until H8). The main thread opens the resource and,
//! after each wake or each 100 ms, takes until a take ends without kind 13
//! and hands in one write for each call taken (only a wake's turn is
//! timed). It prints, a line each:
//! `up <first chain>` once open; `lead <group> <term>` and `follow <group>
//! <term>` when a copy starts or stops leading; `at <applied 0> <commit 0>
//! <applied 1> <commit 1>` at most every 100 ms when one moved. It stops
//! cleanly when its standard input ends, and prints `stopped <released>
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
//! `FERO_BARE_HOP=1`, each line call timed; `FERO_BARE_LISTEN=1`, the
//! listen call on, whole rows, for the hop's fourth case;
//! `FERO_BARE_FAULT=<path>`, R11's plant (2.9, "As built at H7"): once
//! that file is there, the main thread makes a fresh point of resource
//! 1,000, never opened, which Node faults on, so the process writes its
//! tape and aborts with `kernel fault: <text>`;
//! `FERO_BARE_LEAD=<k>`, every group a copy gains handed to server `k` by
//! the transfer's test setting (spec/SHELL.md 5.5, "The server pins");
//! `FERO_BARE_ASKS=1`, each client ask timed inside the server from a line
//! `time` on the standard input on (`io::timing`), and printed before the
//! `stopped` line in the hop's form, `asks <count> <p50 ns> <p99 ns> <max
//! ns>` and `ask-buckets <i>:<count> ...`, 1 µs buckets, then `ask-refused
//! <n>`: only asks answered `done` are timed.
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
    use std::fmt;
    use std::io::{self, Read, Write};
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::thread;
    use std::time::Duration;

    use ::io::clock;
    use ::io::disk::{Disk, FileId, Handle, RealDisk};
    use ::io::kthread::{Call, Loop};
    use ::io::server::{self, Hop, Opts, Server};
    use ::io::timing::AskTimes;
    use ::io::{journal, lease, links, tape};

    /// The real disk, with each flush made `ms` long (the duty plant's disk:
    /// rows handed during a flush wait for the next round).
    struct SlowFlush {
        ms: u64,
    }

    impl fmt::Debug for SlowFlush {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "SlowFlush({} ms)", self.ms)
        }
    }

    impl SlowFlush {
        /// A sleep, not a park: the journal thread is unparked by each send.
        fn slow(&self) {
            thread::sleep(Duration::from_millis(self.ms));
        }
    }

    impl Disk for SlowFlush {
        fn create_new(&self, path: &Path) -> io::Result<Handle> {
            RealDisk.create_new(path)
        }
        fn open_read(&self, path: &Path) -> io::Result<Handle> {
            RealDisk.open_read(path)
        }
        fn open_write(&self, path: &Path) -> io::Result<Handle> {
            RealDisk.open_write(path)
        }
        fn read_at(&self, h: &Handle, at: u64, buf: &mut [u8]) -> io::Result<usize> {
            RealDisk.read_at(h, at, buf)
        }
        fn read_all(&self, h: &Handle) -> io::Result<Vec<u8>> {
            RealDisk.read_all(h)
        }
        fn write_all_at(&self, h: &Handle, at: u64, bytes: &[u8]) -> io::Result<()> {
            RealDisk.write_all_at(h, at, bytes)
        }
        fn write_at(&self, h: &Handle, at: u64, bytes: &[u8]) -> io::Result<usize> {
            RealDisk.write_at(h, at, bytes)
        }
        fn sync_data(&self, h: &Handle) -> io::Result<()> {
            self.slow();
            RealDisk.sync_data(h)
        }
        fn sync_all(&self, h: &Handle) -> io::Result<()> {
            self.slow();
            RealDisk.sync_all(h)
        }
        fn reserve(&self, h: &Handle, len: u64) -> io::Result<()> {
            RealDisk.reserve(h, len)
        }
        fn cut(&self, h: &Handle, len: u64) -> io::Result<()> {
            RealDisk.cut(h, len)
        }
        fn size(&self, h: &Handle) -> io::Result<u64> {
            RealDisk.size(h)
        }
        fn size_of(&self, path: &Path) -> io::Result<u64> {
            RealDisk.size_of(path)
        }
        fn modified_ns(&self, h: &Handle) -> io::Result<u64> {
            RealDisk.modified_ns(h)
        }
        fn set_modified_ns(&self, h: &Handle, ns: u64) -> io::Result<()> {
            RealDisk.set_modified_ns(h, ns)
        }
        fn hard_link(&self, from: &Path, to: &Path) -> io::Result<()> {
            RealDisk.hard_link(from, to)
        }
        fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
            RealDisk.rename(from, to)
        }
        fn remove_file(&self, path: &Path) -> io::Result<()> {
            RealDisk.remove_file(path)
        }
        fn create_dir(&self, path: &Path) -> io::Result<()> {
            RealDisk.create_dir(path)
        }
        fn sync_dir(&self, path: &Path) -> io::Result<()> {
            self.slow();
            RealDisk.sync_dir(path)
        }
        fn list(&self, path: &Path) -> io::Result<Vec<String>> {
            RealDisk.list(path)
        }
        fn read_small(&self, path: &Path) -> io::Result<Vec<u8>> {
            RealDisk.read_small(path)
        }
        fn read_link(&self, path: &Path) -> io::Result<String> {
            RealDisk.read_link(path)
        }
        fn hold(&self, h: &Handle) -> io::Result<bool> {
            RealDisk.hold(h)
        }
        fn file_id(&self, h: &Handle) -> io::Result<FileId> {
            RealDisk.file_id(h)
        }
        fn file_id_of(&self, path: &Path) -> io::Result<FileId> {
            RealDisk.file_id_of(path)
        }
    }

    /// A test switch's value from the environment.
    fn switch(name: &str) -> Option<String> {
        std::env::var(name).ok().filter(|v| !v.is_empty())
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
        let mut fault = switch("FERO_BARE_FAULT").map(PathBuf::from);
        let asks = switch("FERO_BARE_ASKS").is_some().then(|| Arc::new(AskTimes::default()));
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
            links: links::Dials::default(),
            raft: kernel::Dials {
                transfer: switch("FERO_BARE_LEAD")
                    .and_then(|v| v.parse::<u32>().ok())
                    .map(|k| (kernel::Dials::EVERY_GROUP, k)),
                ..kernel::Dials::default()
            },
            flow: kernel::flow::Dials::default(),
            run: Loop::SHELL,
            tape: tape::Dials::SHELL,
            wake: Some(thread::current()),
            on_lost: lease::stop_process(),
            halt: server::stop_process(),
            early: switch("FERO_BARE_EARLY").is_some(),
            asks: asks.clone(),
        };
        let s = match Server::start(opts) {
            Ok(s) => s,
            Err(server::Error::Refused(r)) => r.stop(),
            Err(e) => {
                let _ = writeln!(io::stderr(), "bare: {e}");
                std::process::exit(1)
            }
        };
        // The standard input's end is the clean stop; a line `time` starts
        // the asks' timing.
        let stop = Arc::new(AtomicBool::new(false));
        let main = thread::current();
        let st = Arc::clone(&stop);
        let timer = asks.clone();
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
        if switch("FERO_BARE_LISTEN").is_some() {
            // Call 7 on resource `opened.line`, whole rows: no field named.
            let _ = s.call(Call::Listen { resource: opened.line, on: true, fields: Vec::new() });
        }
        say(&format!("up {}", s.first_chain()));
        // A take's room: 64 MiB, not the main thread's 1 MiB (server/main.ts),
        // since a reopen's restore of some 30,000 entries makes one notices
        // item past 1 MiB, which Node refuses as the caller's fault.
        let mut buf = vec![0; 64 << 20];
        let mut timed = hop.then(Hop::default);
        let mut leads = [false; 2];
        let mut at = [0u64; 4];
        let mut said_at = 0;
        let mut wakes = 0;
        while !stop.load(Ordering::Acquire) {
            thread::park_timeout(Duration::from_millis(100));
            if fault.as_deref().is_some_and(Path::exists) {
                // The plant, once: a call with no answer, since the
                // process stops at it.
                fault = None;
                s.post(Call::Fresh { resource: 1_000 });
            }
            // Only a turn a wake brought is timed (2.8): the 100 ms turn is
            // this stand-in's own, and finds the kernel thread parked.
            let st = s.stats();
            let woke = st.wakes.load(Ordering::Acquire);
            let _ = s.turn(&mut buf, if woke == wakes { None } else { timed.as_mut() });
            wakes = woke;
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
        let st = Arc::clone(s.stats());
        let tape = Arc::clone(s.tape_counts());
        let released = s.stop();
        let pauses: Vec<String> = st.pauses.iter().map(|p| p.load(Ordering::Acquire).to_string()).collect();
        say(&format!(
            "stopped {released} blocks {} pauses {} tape-lost {}",
            st.blocks.load(Ordering::Acquire),
            pauses.join("/"),
            tape.lost.load(Ordering::Acquire)
        ));
    }
}
