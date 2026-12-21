//! `many`: one server with any number of resources (FRAME.md), started as
//! `bare` starts one: `io`'s `Server` with the shell's own dials, and a
//! stand-in main thread that turns after each wake and drops what it takes.
//!
//! `many <dir> <hosts> <me>`. It prints `up` once it can be told what to
//! open, then reads its standard input, a line a command:
//! - `open <prefix> <from> <n>`: opens `<prefix><from>` and the next, `n` in
//!   all, in order; prints `opened <prefix> <from> <n> <ns>`, the time the
//!   calls took;
//! - `close <name>` and `reopen <name>`: prints `closed <name>`, or
//!   `reopened <name> <ns>`;
//! - `health`: prints `health groups <n> leads <n> known <n> applied <sum>
//!   commit <sum>`, over the copies this server holds: how many lead, how many
//!   know their leader, and their applied and commit indexes summed;
//! - the end of the input: a clean stop, then `stopped <released> blocks <n>
//!   pauses <a>/<b>/<c>/<d> tape-lost <bytes> turns <n> turn-max <ns>`, the
//!   last two the main thread's turns and its longest one.
//!
//! `MANY_LEAD=<k>` hands every group's lead to server `k`, as `bare`'s
//! `FERO_BARE_LEAD`. `setting()` is the one place that names a build's own
//! switch for its kernel threads.

use std::collections::BTreeMap;
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, TryRecvError};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use io::disk::RealDisk;
use io::kthread::{self, Call, Loop};
use io::room::Room;
use io::server::{self, Opts, Server};
use io::{clock, journal, lease, links, tape};

fn say(line: &str) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{line}");
    let _ = out.flush();
}

/// A build with one kernel thread has no setting: any other asked for is
/// refused, so a run never times a form it did not start.
fn setting() {
    let asked = std::env::var("FERO_BARE_THREADS").unwrap_or_default();
    if !(asked.is_empty() || asked == "one") {
        eprintln!("many: this build runs one kernel thread, not `{asked}`");
        std::process::exit(2);
    }
}

/// Reads a varint at `at`, moving it on.
fn varint(b: &[u8], at: &mut usize) -> u64 {
    let (mut v, mut shift) = (0u64, 0);
    loop {
        let x = b[*at];
        *at += 1;
        v |= u64::from(x & 127) << shift;
        shift += 7;
        if x < 128 {
            return v;
        }
    }
}

/// Health's group rows (SHAPES 10.5) as one line.
fn health(b: &[u8]) -> String {
    let (mut at, mut groups, mut leads, mut known, mut applied, mut commit) = (0, 0u64, 0u64, 0u64, 0u64, 0u64);
    while at < b.len() {
        let kind = b[at];
        at += 1;
        let len = usize::try_from(varint(b, &mut at)).expect("many: a row's length");
        if kind == 1 {
            let mut x = at + 18;
            groups += 1;
            leads += u64::from(b[x] == 1);
            x += 1;
            let _term = varint(b, &mut x);
            known += u64::from(varint(b, &mut x) != 0);
            commit += varint(b, &mut x);
            applied += varint(b, &mut x);
        }
        at += len;
    }
    format!("health groups {groups} leads {leads} known {known} applied {applied} commit {commit}")
}

fn main() {
    server::panic_hook();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [dir, hosts, me] = args.as_slice() else {
        eprintln!("usage: many <dir> <hosts> <me>");
        std::process::exit(2)
    };
    setting();
    let lead = std::env::var("MANY_LEAD").ok().and_then(|v| v.parse::<u32>().ok());
    let raft = kernel::Dials { transfer: lead.map(|k| (kernel::Dials::EVERY_GROUP, k)), ..kernel::Dials::default() };
    let opts = Opts {
        project: "shop".into(),
        hosts: hosts.split(',').map(String::from).collect(),
        me: me.parse().expect("many: <me> is a place in <hosts>"),
        dir: PathBuf::from(dir),
        disk: Arc::new(RealDisk),
        lease: lease::Dials::SHELL,
        journal: journal::Dials::SHELL,
        links: links::Dials::default(),
        raft,
        flow: kernel::flow::Dials::default(),
        run: Loop::SHELL,
        tape: tape::Dials::SHELL,
        wake: Some(kthread::unpark(thread::current())),
        on_lost: lease::stop_process(),
        halt: server::stop_process(),
        early: false,
        asks: None,
        tape_off: false,
        split: false,
        tls: None,
        meter: None,
    };
    let s = match Server::start(opts) {
        Ok(s) => s,
        Err(server::Error::Refused(r)) => r.stop(),
    };
    let (tx, rx) = mpsc::channel::<String>();
    let main = thread::current();
    thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                return;
            }
            main.unpark();
        }
        drop(tx);
        main.unpark();
    });
    say("up");
    let mut open: BTreeMap<String, u64> = BTreeMap::new();
    let mut room = Room::new(1 << 20);
    let (mut turns, mut longest) = (0u64, 0u64);
    let one = |s: &Server, name: &str| s.call(Call::Open { name: name.into(), options: vec![8, 0] }).line;
    loop {
        if s.wait_wake(Duration::from_millis(5)) {
            let from = clock::steady_ns();
            let _ = s.turn(&mut room, None);
            turns += 1;
            longest = longest.max(clock::steady_ns() - from);
        }
        let line = match rx.try_recv() {
            Ok(l) => l,
            Err(TryRecvError::Empty) => continue,
            Err(TryRecvError::Disconnected) => break,
        };
        let words: Vec<&str> = line.split_whitespace().collect();
        let from = clock::steady_ns();
        match words.as_slice() {
            ["open", prefix, first, n] => {
                let (first, n): (u64, u64) = (first.parse().unwrap_or(0), n.parse().unwrap_or(0));
                for k in first..first + n {
                    let name = format!("{prefix}{k}");
                    let number = one(&s, &name);
                    open.insert(name, number);
                    // The main thread goes on turning while it opens.
                    if s.wait_wake(Duration::ZERO) {
                        let _ = s.turn(&mut room, None);
                    }
                }
                say(&format!("opened {prefix} {first} {n} {}", clock::steady_ns() - from));
            }
            ["close", name] => {
                if let Some(number) = open.remove(*name) {
                    let _ = s.call(Call::Close { resource: number });
                }
                say(&format!("closed {name}"));
            }
            ["reopen", name] => {
                let number = one(&s, name);
                open.insert((*name).into(), number);
                say(&format!("reopened {name} {}", clock::steady_ns() - from));
            }
            ["health"] => {
                let a = s.call(Call::Health(std::mem::take(&mut room)));
                room = a.room.expect("many: a read of health gives its room back");
                say(&health(room.filled(a.line)));
            }
            _ => say(&format!("not known: {line}")),
        }
    }
    let st = Arc::clone(s.stats());
    let counts = Arc::clone(s.tape_counts());
    let released = s.stop();
    let pauses: Vec<String> = st.pauses.iter().map(|p| p.load(Ordering::Acquire).to_string()).collect();
    say(&format!(
        "stopped {released} blocks {} pauses {} tape-lost {} turns {turns} turn-max {longest}",
        st.blocks.load(Ordering::Acquire),
        pauses.join("/"),
        counts.lost.load(Ordering::Acquire)
    ));
}
