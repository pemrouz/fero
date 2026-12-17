//! `load`: a client of one session over real sockets (spec/SHELL.md 2.2,
//! "As built at H6"; the client is `io::load`).
//!
//! `load <hosts> <seconds> [<window> [<rows> [<calls> [<rate> [<spread>]]]]]`:
//! writes to `orders` of project `shop` on the servers `hosts` (addresses
//! with commas between) for that many seconds, `window` asks in flight
//! (8), over `rows` rows (0, the one row `r`), `calls` of each 100 asks
//! calls (0), at most `rate` asks a second (0, as fast as the window
//! lets), with `spread` 1 each row in a partition of its own (0). It then
//! waits for the asks in flight and prints `answered <n> again <n> links
//! <n>`.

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
    use std::io::{self, Write};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::thread;
    use std::time::Duration;

    use ::io::clock;
    use ::io::load::{Load, Opts};

    fn usage() -> ! {
        let _ =
            writeln!(io::stderr(), "usage: load <hosts> <seconds> [<window> [<rows> [<calls> [<rate> [<spread>]]]]]");
        std::process::exit(2)
    }

    pub fn main() {
        let args: Vec<String> = std::env::args().skip(1).collect();
        if args.len() < 2 {
            usage();
        }
        let hosts: Vec<String> = args[0].split(',').map(String::from).collect();
        let num = |i: usize, or: u64| args.get(i).map_or(Ok(or), |a| a.parse::<u64>()).unwrap_or_else(|_| usage());
        let seconds = num(1, 0);
        // A session's stream: bit 63, a deriver's mark stream, and bit 62
        // clear.
        let seed = clock::random16().unwrap_or([7; 16]);
        let stream =
            u64::from_le_bytes([seed[0], seed[1], seed[2], seed[3], seed[4], seed[5], seed[6], seed[7]]) >> 2 | 1;
        let mut o = Opts::new("shop", &hosts, "orders", stream);
        o.window = usize::try_from(num(2, 8)).unwrap_or(8);
        o.rows = num(3, 0);
        o.calls = num(4, 0);
        o.rate = num(5, 0);
        o.spread = num(6, 0) == 1;
        let stop = Arc::new(AtomicBool::new(false));
        let st = Arc::clone(&stop);
        thread::spawn(move || {
            // A park may end early, so it parks again until the time is up.
            let end = clock::steady_ns().saturating_add(seconds.saturating_mul(1_000_000_000));
            loop {
                let now = clock::steady_ns();
                if now >= end {
                    break;
                }
                thread::park_timeout(Duration::from_nanos(end - now));
            }
            st.store(true, Ordering::Release);
        });
        let mut l = Load::new(o);
        let shown = l.shown();
        if let Err(e) = l.run(u64::MAX, &stop, true) {
            let _ = writeln!(io::stderr(), "{e}");
            std::process::exit(1);
        }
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
