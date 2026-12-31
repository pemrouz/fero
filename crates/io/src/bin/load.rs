//! `load`: a client of one session over real sockets (spec/SHELL.md 2.2;
//! the client is `io::load`).
//!
//! `load <hosts> <seconds> [<window> [<rows> [<calls> [<rate> [<spread>]]]]]`:
//! writes to `orders` of project `shop` on the servers `hosts` (addresses
//! with commas between) for that many seconds, `window` asks in flight
//! (8), over `rows` rows (0, the one row `r`), `calls` of each 100 asks
//! calls (0), at most `rate` asks a second (0, as fast as the window
//! lets), with `spread` 1 each row in a partition of its own (0). It then
//! waits for the asks in flight and prints `answered <n> again <n> links
//! <n>`. `--resource <name>` writes to that resource in place of `orders`.
//!
//! The pins' options (spec/SHELL.md 5.5), anywhere among the arguments:
//! `--bytes <n>`, each value a text of `n` bytes; `--draw <seed>`, each
//! timed write's row drawn; `--fill`, each row written once first, then
//! `filled` printed, the seconds counted from there (with 0 seconds, the
//! fill alone); `--marks`, after each answer the next write waits for the
//! next 1 ms mark; `--frame <n>`, at most `n` asks a frame; `--every`, a
//! line each second of the timed part, `at <s> answered <n> most <k>`: `n`
//! every write answered so far, the fill's among them, and `k` the most
//! writes in flight at any send in that second (0 in a second with no
//! send); `--number`, each value the write's number below 1,000,000, an
//! int, so a running sum reads the rows (5.5, "The rows on the addon");
//! `--one`, each row's key the one text step `p<k>`, its partition alone,
//! so a server's `data` reads the rows (it spreads them).
//!
//! `--watch <n>` makes it PERF-11's subscribers in place of a writer
//! (spec/SHELL.md 5.5; `io::load::watch`): `n` links to the first of
//! `hosts`, each with a state-mode `SUB` of each group of the whole
//! resource. It prints `pictured` once every link has had both pictures
//! whole, and, with `--every`, a line each second from the first delivery,
//! `at <s> delivered <n> ended <k>`, with ` cpu <ticks>` after it when
//! `--cpu <pid>` names a process: its user and system time in clock ticks,
//! read just after the count. It ends `seconds` after the first delivery
//! and prints `age from <s>: p50 <ms> p99 <ms> most <ms> of <n> deliveries`,
//! the deliveries' ages from second `s` on (`--late <s>`, 0 if not named;
//! `none` for no delivery then), then `delivered <n> ended <k> rows <n>`; it
//! exits 1 if a link broke. An `END` before every picture is whole, or before the first
//! delivery, makes it print `cut` and end at once, status 1, as no picture
//! or delivery may follow it (5.5, "The rows on the addon", the pictures).
//! With `--credit` each link sends a window of 2 MiB and frees what it
//! reads, as a client does (spec/SURFACE.md 5.19 picks 1 and 6); without,
//! it sends none. With `--log`, paced alike, each subscription is a log
//! reader's: every record from its start on (spec/LOG.md). With `--ws` each
//! link is a web page's, a WebSocket (spec/BROWSER.md 5).
//!
//! `--tls <dir>`, only in a build with the test feature `tls-timing`
//! (spec/SHELL.md 2.11): each link, the writer's and the subscribers',
//! under TLS, the server checked against the folder's `ca.pem`; a build
//! without the feature stops with status 2.

// Off Linux the crate is its start check alone (spec/SHELL.md 1.1), so the
// binary only refuses `no-server-here`.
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
    use std::io::{self, Write};
    use std::path::Path;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::thread;
    use std::time::Duration;

    use ::io::clock;
    use ::io::disk::RealDisk;
    use ::io::load::{watch, Load, Opts};
    use ::io::sock;

    fn usage() -> ! {
        let _ =
            writeln!(io::stderr(), "usage: load <hosts> <seconds> [<window> [<rows> [<calls> [<rate> [<spread>]]]]] [--resource <name>] [--bytes <n>] [--draw <seed>] [--fill] [--marks] [--frame <n>] [--every] [--number] [--one] [--watch <n> [--cpu <pid>] [--late <s>] [--credit] [--log] [--ws]] [--tls <dir>]");
        std::process::exit(2)
    }

    /// The pins' options, taken out of the arguments.
    #[derive(Default)]
    struct Named {
        resource: Option<String>,
        bytes: usize,
        draw: u64,
        fill: bool,
        marks: bool,
        frame: usize,
        every: bool,
        number: bool,
        one: bool,
        watch: usize,
        cpu: u32,
        late: u64,
        windows: [u64; 3],
        ws: bool,
        tls: Option<sock::Keys>,
    }

    fn named(all: Vec<String>) -> (Vec<String>, Named) {
        let mut args = Vec::new();
        let mut n = Named::default();
        let mut it = all.into_iter();
        while let Some(a) = it.next() {
            if a == "--tls" {
                let dir = it.next().unwrap_or_else(|| usage());
                n.tls = Some(sock::Keys::read(&RealDisk, Path::new(&dir), false).unwrap_or_else(|e| {
                    let _ = writeln!(io::stderr(), "load: --tls: {e}");
                    std::process::exit(2)
                }));
                continue;
            }
            if a == "--resource" {
                n.resource = Some(it.next().unwrap_or_else(|| usage()));
                continue;
            }
            let mut value = || it.next().and_then(|v| v.parse::<u64>().ok()).unwrap_or_else(|| usage());
            match a.as_str() {
                "--bytes" => n.bytes = usize::try_from(value()).unwrap_or_else(|_| usage()),
                "--draw" => n.draw = value(),
                "--frame" => n.frame = usize::try_from(value()).unwrap_or_else(|_| usage()),
                "--fill" => n.fill = true,
                "--marks" => n.marks = true,
                "--every" => n.every = true,
                "--number" => n.number = true,
                "--one" => n.one = true,
                "--watch" => n.watch = usize::try_from(value()).unwrap_or_else(|_| usage()),
                "--cpu" => n.cpu = u32::try_from(value()).unwrap_or_else(|_| usage()),
                "--late" => n.late = value(),
                "--credit" => n.windows = watch::CREDIT,
                "--log" => n.windows = watch::LOG,
                "--ws" => n.ws = true,
                _ if a.starts_with("--") => usage(),
                _ => args.push(a),
            }
        }
        (args, n)
    }

    fn say(line: &str) {
        let mut out = io::stdout().lock();
        let _ = writeln!(out, "{line}");
        let _ = out.flush();
    }

    /// `--watch`: the subscribers, counted each second from the first
    /// delivery; it never returns.
    fn watch(hosts: &[String], seconds: u64, named: &Named) -> ! {
        let o = watch::Opts {
            project: "shop".into(),
            host: hosts[0].clone(),
            resource: named.resource.clone().unwrap_or_else(|| "orders".into()),
            links: named.watch,
            tls: named.tls.clone(),
            windows: named.windows,
            ws: named.ws,
        };
        let (w, _threads) = watch::start(&o).unwrap_or_else(|e| {
            let _ = writeln!(io::stderr(), "{e}");
            std::process::exit(1)
        });
        let links = u64::try_from(named.watch).unwrap_or(u64::MAX);
        let broken = || w.broken.load(Ordering::Acquire) > 0;
        // An `END` before the pictures are whole or before the first
        // delivery: the waits below would never end.
        let cut = || w.ended.load(Ordering::Acquire) > 0;
        // The ages' counts at second `late`: those from then on are said.
        let mut base = (named.late == 0).then(|| vec![0; watch::MOST_AGE + 1]);
        let quit = |code: i32, base: Option<&[u64]>| -> ! {
            let ages = base.map_or_else(
                || "none".into(),
                |b| {
                    let now: Vec<u64> = w.ages.counts().iter().zip(b).map(|(n, b)| n - b).collect();
                    watch::ages_said(&now)
                },
            );
            say(&format!("age from {}: {ages}", named.late));
            say(&format!("pictures: {} bytes", w.picture_bytes.load(Ordering::Acquire)));
            say(&format!(
                "delivered {} ended {} rows {}",
                w.delivered.load(Ordering::Acquire),
                w.ended.load(Ordering::Acquire),
                w.rows.load(Ordering::Acquire)
            ));
            std::process::exit(code)
        };
        while w.pictured.load(Ordering::Acquire) < links {
            if broken() {
                quit(1, base.as_deref());
            }
            if cut() {
                say("cut");
                quit(1, base.as_deref());
            }
            thread::park_timeout(Duration::from_millis(1));
        }
        say("pictured");
        while w.first.load(Ordering::Acquire) == 0 {
            if broken() {
                quit(1, base.as_deref());
            }
            if cut() {
                say("cut");
                quit(1, base.as_deref());
            }
            thread::park_timeout(Duration::from_millis(1));
        }
        let start = w.first.load(Ordering::Acquire);
        let end = start.saturating_add(seconds.saturating_mul(1_000_000_000));
        let late = start.saturating_add(named.late.saturating_mul(1_000_000_000));
        let mut next = 1;
        loop {
            let now = clock::steady_ns();
            if base.is_none() && now >= late {
                base = Some(w.ages.counts());
            }
            if named.every && now >= start.saturating_add(next * 1_000_000_000) {
                let delivered = w.delivered.load(Ordering::Acquire);
                let ended = w.ended.load(Ordering::Acquire);
                let cpu = if named.cpu == 0 {
                    String::new()
                } else {
                    watch::cpu_ticks(named.cpu).map_or_else(|| " cpu -".into(), |t| format!(" cpu {t}"))
                };
                say(&format!("at {next} delivered {delivered} ended {ended}{cpu}"));
                next += 1;
            }
            if now >= end {
                break;
            }
            let mut wake = if named.every { end.min(start.saturating_add(next * 1_000_000_000)) } else { end };
            if base.is_none() {
                wake = wake.min(late);
            }
            thread::park_timeout(Duration::from_nanos(wake.saturating_sub(now)));
        }
        quit(i32::from(broken()), base.as_deref())
    }

    pub fn main() {
        let (args, named) = named(std::env::args().skip(1).collect());
        if args.len() < 2 {
            usage();
        }
        let hosts: Vec<String> = args[0].split(',').map(String::from).collect();
        let num = |i: usize, or: u64| args.get(i).map_or(Ok(or), |a| a.parse::<u64>()).unwrap_or_else(|_| usage());
        let seconds = num(1, 0);
        if named.watch > 0 {
            watch(&hosts, seconds, &named);
        }
        // A session's stream: bit 63, a deriver's mark stream, and bit 62
        // clear.
        let seed = clock::random16().unwrap_or([7; 16]);
        let stream =
            u64::from_le_bytes([seed[0], seed[1], seed[2], seed[3], seed[4], seed[5], seed[6], seed[7]]) >> 2 | 1;
        let mut o = Opts::new("shop", &hosts, named.resource.as_deref().unwrap_or("orders"), stream);
        o.window = usize::try_from(num(2, 8)).unwrap_or(8);
        o.rows = num(3, 0);
        let rows = o.rows;
        o.calls = num(4, 0);
        o.rate = num(5, 0);
        o.spread = num(6, 0) == 1;
        o.bytes = named.bytes;
        o.draw = named.draw;
        o.fill = named.fill;
        o.marks = if named.marks { 1_000_000 } else { 0 };
        o.frame = named.frame;
        o.number = named.number;
        o.one = named.one;
        o.tls = named.tls.clone();
        let fill = o.fill;
        let every = named.every;
        let stop = Arc::new(AtomicBool::new(false));
        let st = Arc::clone(&stop);
        let mut l = Load::new(o);
        let shown = l.shown();
        let sh = Arc::clone(&shown);
        let timer = thread::spawn(move || {
            // The seconds count from the fill's end; a fill waits here.
            while !sh.filled.load(Ordering::Acquire) {
                thread::park_timeout(Duration::from_millis(1));
            }
            if fill {
                let mut out = io::stdout().lock();
                let _ = writeln!(out, "filled");
                let _ = out.flush();
            }
            let start = clock::steady_ns();
            let end = start.saturating_add(seconds.saturating_mul(1_000_000_000));
            let mut next = 1;
            // A park may end early, so it parks again until the time is up.
            loop {
                let now = clock::steady_ns();
                if every && now >= start.saturating_add(next * 1_000_000_000) {
                    let mut out = io::stdout().lock();
                    let answered = sh.answered.load(Ordering::Acquire);
                    let most = sh.most.swap(0, Ordering::Relaxed);
                    let _ = writeln!(out, "at {next} answered {answered} most {most}");
                    let _ = out.flush();
                    next += 1;
                }
                if now >= end {
                    break;
                }
                let wake = if every { end.min(start.saturating_add(next * 1_000_000_000)) } else { end };
                thread::park_timeout(Duration::from_nanos(wake.saturating_sub(now)));
            }
            st.store(true, Ordering::Release);
        });
        // A fill with no seconds after it writes the fill alone.
        let writes = if fill && seconds == 0 { rows } else { u64::MAX };
        if let Err(e) = l.run(writes, &stop, true) {
            let _ = writeln!(io::stderr(), "{e}");
            std::process::exit(1);
        }
        // The timer's lines first: it ends once its seconds after the
        // fill are up, which `run` waited for or a fill alone has reached.
        let _ = timer.join();
        let mut out = io::stdout().lock();
        let _ = writeln!(
            out,
            "answered {} again {} links {}",
            shown.answered.load(Ordering::Acquire),
            shown.again.load(Ordering::Acquire),
            shown.links.load(Ordering::Acquire)
        );
    }
}
