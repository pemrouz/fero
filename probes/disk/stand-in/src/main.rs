//! The disk round's stand-in (probes/disk/README.md): three processes on one
//! disk, each with a journal writer that always has a round ready and a tape
//! writer at a fixed rate. It holds no fero code.
//!
//!   stand-in read <form> <tape MB/s> <warm-up s> <reading s> <folder>
//!   stand-in table <file of readings>

mod journal;
mod segments;
mod table;
mod tape;

use std::fmt::Display;
use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{exit, Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

/// The processes that share the disk, as the pins' three servers do.
const PROCESSES: u64 = 3;
/// The most bytes all files of a reading may hold: under 20 GB, with room
/// for what is written while the last round ends.
const MOST: u64 = 19_500_000_000;

/// How a journal writer uses the disk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    Base,
    Early,
    Written,
    Direct,
    /// `direct` over blocks written before.
    Both,
    /// `both` with each write itself flushed (O_DSYNC), and no flush call.
    Through,
}

impl Form {
    pub const ALL: [Form; 6] = [Form::Base, Form::Early, Form::Written, Form::Direct, Form::Both, Form::Through];

    pub fn name(self) -> &'static str {
        match self {
            Form::Base => "base",
            Form::Early => "early",
            Form::Written => "written",
            Form::Direct => "direct",
            Form::Both => "both",
            Form::Through => "through",
        }
    }

    /// If the segments' blocks hold old bytes before the run.
    pub fn over_old(self) -> bool {
        matches!(self, Form::Written | Form::Both | Form::Through)
    }

    /// If its writes go past the page cache, two rounds under way at a time.
    pub fn past_cache(self) -> bool {
        matches!(self, Form::Direct | Form::Both | Form::Through)
    }

    fn of(name: &str) -> Option<Form> {
        Form::ALL.into_iter().find(|f| f.name() == name)
    }
}

/// One reading's settings.
#[derive(Clone, Copy, Debug)]
pub struct Plan {
    pub form: Form,
    /// The tape's bytes a second in each process.
    pub tape: u64,
    pub warm: Duration,
    pub reading: Duration,
}

impl Plan {
    pub fn whole(&self) -> Duration {
        self.warm + self.reading
    }

    /// If `at`, a time since the start, is inside the reading.
    pub fn counts(&self, at: Duration) -> bool {
        at > self.warm && at <= self.whole()
    }

    /// The segments one process may hold at once: its share of `MOST` once
    /// every tape has its bytes.
    pub fn segments(&self) -> u64 {
        let tapes = PROCESSES * self.tape * self.whole().as_secs();
        MOST.saturating_sub(tapes) / PROCESSES / segments::SEGMENT
    }
}

/// The value, or the end of the process: a failed call spoils the reading.
pub fn must<T, E: Display>(r: Result<T, E>, what: &str) -> T {
    r.unwrap_or_else(|e| {
        eprintln!("stand-in: {what}: {e}");
        exit(1)
    })
}

/// Bytes no disk or file system can press smaller.
pub fn noise(len: usize) -> Vec<u8> {
    let mut x = 0x9e37_79b9_7f4a_7c15u64;
    let mut out = Vec::with_capacity(len + 8);
    while out.len() < len {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        out.extend_from_slice(&x.to_le_bytes());
    }
    out.truncate(len);
    out
}

fn usage() -> ! {
    eprintln!(
        "usage: stand-in read <base|early|written|direct|both|through> <tape MB/s> <warm-up s> <reading s> <folder>"
    );
    eprintln!("       stand-in table <file of readings>");
    exit(2)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args[..] {
        ["read", form, tape, warm, reading, folder] => {
            let _ = plan(form, tape, warm, reading);
            println!("{}", read(&args[1..5], Path::new(folder)));
        }
        ["process", form, tape, warm, reading, folder] => {
            process(&plan(form, tape, warm, reading), Path::new(folder));
        }
        ["table", file] => print!("{}", table::table(&must(fs::read_to_string(file), file))),
        _ => usage(),
    }
}

fn plan(form: &str, tape: &str, warm: &str, reading: &str) -> Plan {
    let (Some(form), Ok(tape), Ok(warm), Ok(reading)) =
        (Form::of(form), tape.parse::<u64>(), warm.parse(), reading.parse::<u64>())
    else {
        usage()
    };
    let plan =
        Plan { form, tape: tape * 1_000_000, warm: Duration::from_secs(warm), reading: Duration::from_secs(reading) };
    if reading == 0 || plan.segments() < segments::FEWEST {
        eprintln!("stand-in: a reading of 0 s, or one whose tapes leave the journals no room under 20 GB");
        exit(2)
    }
    plan
}

/// Starts the processes, lets them go together once each has its files, and
/// gives the first one's line.
fn read(settings: &[&str], folder: &Path) -> String {
    let me = must(std::env::current_exe(), "own path");
    let mut children: Vec<(Child, BufReader<_>)> = Vec::new();
    for n in 1..=PROCESSES {
        let own: PathBuf = folder.join(format!("process-{n}"));
        must(fs::create_dir(&own), "a process's folder");
        let mut c = Command::new(&me);
        c.arg("process").args(settings).arg(&own).stdin(Stdio::piped()).stdout(Stdio::piped());
        let mut child = must(c.spawn(), "a process");
        let out = child.stdout.take().unwrap_or_else(|| usage());
        children.push((child, BufReader::new(out)));
    }
    for (_, out) in &mut children {
        let mut line = String::new();
        must(out.read_line(&mut line), "a process's word");
        if line != "ready\n" {
            eprintln!("stand-in: a process ended before it was ready");
            exit(1)
        }
    }
    for (child, _) in &mut children {
        if let Some(mut to) = child.stdin.take() {
            must(to.write_all(b"go\n"), "the start");
        }
    }
    let mut said = Vec::new();
    let mut good = true;
    for (mut child, mut out) in children {
        let mut line = String::new();
        must(out.read_to_string(&mut line), "a process's line");
        good &= must(child.wait(), "a process's end").success();
        said.push(line);
    }
    if !good {
        eprintln!("stand-in: a process failed, so there is no reading");
        exit(1)
    }
    said[0].trim_end().to_string()
}

/// One process: a journal writer and a tape writer.
fn process(plan: &Plan, folder: &Path) {
    let segs = must(segments::Segments::open(plan, folder), "the first segments");
    let tape = tape::open(plan, folder);
    println!("ready");
    let mut go = String::new();
    must(io::stdin().read_line(&mut go), "the start");
    if go != "go\n" {
        exit(1)
    }
    let start = Instant::now();
    let p = *plan;
    let tape = tape.map(|f| thread::spawn(move || tape::run(&p, &f, start)));
    let meter = journal::run(plan, segs, start);
    let taped = tape.map_or(0, |t| t.join().unwrap_or_else(|_| exit(1)));
    println!("{}", meter.line(plan, taped));
}
