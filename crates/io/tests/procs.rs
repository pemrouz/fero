//! A table's take between real processes (spec/DISK.md 2.3 to 2.6), on
//! real temporary roots and the real `/proc`: a child that holds table
//! `a` until it is killed with `SIGKILL`, while this test's take waits; a
//! child left a zombie; two children racing for a table whose holder died;
//! six children racing for a table held by a dead start, never two holding
//! at once. And a server that follows the table of a `bare` process killed
//! (2.13).
//!
//! A child is this test binary run again on its test `child`, which does
//! nothing unless `IO_LEASE_CHILD` names a root. It opens the root, takes
//! `a`, prints `held <n>` (group 0's hold) or `refused <code>`, then, by
//! `IO_LEASE_MODE`: `hold` holds until it is killed; `exit` ends at once,
//! its hold and record left behind; `race` holds for a second, then lets
//! go and ends; `named` takes a name that is not UTF-8 before its open,
//! `renamed` after it, and both hold. `stress` prints only once it has
//! let go: while it holds it makes the file `holding` in the root, a name
//! only a holder makes and which it removes before it lets go, so a second
//! holder at the same time fails to make it; it prints `held <n> ok`, or
//! `held <n> double` if `holding` was there.

mod common;

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use ::io::dir::{self, Life};
use ::io::disk::{Disk, RealDisk};
use ::io::hold::{Taken, Takes, Waits};
use ::io::lease::{stop_process, Dials, Error, Me, OnLost};
use ::io::server::{Opts, Server};
use common::bare::{Proc, NAME};
use common::server::{halted, leads, open, opts as opts_at, ports, turn_until, Halts};
use common::{opts, Scratch, DIALS};

/// A start on the root and its take of `a`.
struct Holding {
    life: Life,
    takes: Takes,
    taken: Taken,
}

impl Holding {
    /// Opens `at` and takes `a`, telling `waiting` each holder it waits on.
    fn take(at: &Path, on: OnLost, waiting: &dyn Fn(Option<Waits>)) -> Result<Holding, Error> {
        let disk: Arc<dyn Disk> = Arc::new(RealDisk);
        let life = dir::open(disk.clone(), at, &opts(), on)?;
        let me = life.lease().record().who.clone();
        let takes = Takes {
            disk,
            root: at.into(),
            objects: Some(Path::new(at).join("objects")),
            word: life.word(),
            member: life.member(),
            me,
            dials: DIALS,
            apart: true,
            held: Arc::default(),
            noted: Arc::default(),
            naps: Arc::default(),
        };
        let taken = common::take_table(&takes, "a", &|| common::first_file(&life.files(), 1), waiting)?;
        Ok(Holding { life, takes, taken })
    }

    /// Group 0's hold.
    fn n(&self) -> u64 {
        self.taken.holds[0].n
    }

    /// A clean stop: each hold let go, then the record deleted (DISK 2.6).
    fn release(self) {
        self.takes.let_go(&self.taken.holds, 0).unwrap();
        assert!(self.life.release().unwrap());
    }
}

/// The child's side: see the module's page.
#[test]
fn child() {
    let Some(at) = std::env::var_os("IO_LEASE_CHILD") else { return };
    let mode = std::env::var("IO_LEASE_MODE").unwrap_or_default();
    let rename = || fs::write("/proc/self/comm", "складмагазина").unwrap();
    if mode == "named" {
        rename();
    }
    let r = Holding::take(Path::new(&at), stop_process(), &|_| {});
    let mut out = std::io::stdout();
    let o = match r {
        Ok(o) if mode == "stress" => o,
        Ok(o) => {
            if mode == "renamed" {
                rename();
            }
            writeln!(out, "held {}", o.n()).unwrap();
            o
        }
        Err(Error::Refused(r)) => {
            writeln!(out, "refused {}", r.code).unwrap();
            return;
        }
        Err(e) => panic!("{e}"),
    };
    out.flush().unwrap();
    match mode.as_str() {
        "exit" => std::process::exit(0),
        "stress" => {
            let holding = Path::new(&at).join("holding");
            let alone = fs::File::options().write(true).create_new(true).open(&holding).is_ok();
            thread::sleep(Duration::from_millis(100));
            if alone {
                fs::remove_file(&holding).unwrap();
            }
            let n = o.n();
            o.release();
            writeln!(out, "held {n} {}", if alone { "ok" } else { "double" }).unwrap();
        }
        "race" => {
            thread::sleep(Duration::from_secs(1));
            o.release();
        }
        _ => {
            thread::sleep(Duration::from_secs(30));
            std::process::exit(1)
        }
    }
}

/// A child on `dir` in `mode`, and what it said: `held <n>` or
/// `refused <code>`.
fn spawn(dir: &Scratch, mode: &str) -> (Child, BufReader<ChildStdout>) {
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["child", "--exact", "--nocapture", "--test-threads", "1"])
        .env("IO_LEASE_CHILD", dir.path())
        .env("IO_LEASE_MODE", mode)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let out = BufReader::new(child.stdout.take().unwrap());
    (child, out)
}

/// The child's answer line.
fn said(out: &mut BufReader<ChildStdout>) -> String {
    // The test runner may have begun its own line (`test child ... `).
    for line in out.lines() {
        let line = line.unwrap();
        if let Some(at) = line.find("held ").or_else(|| line.find("refused ")) {
            return line[at..].to_string();
        }
    }
    "nothing".into()
}

/// The holders a take waited on, by address.
type Seen = Arc<Mutex<Vec<String>>>;

/// This test's take of `a` on a thread, and the holders it waited on.
fn take_here(dir: &Scratch) -> (thread::JoinHandle<Result<Holding, Error>>, Seen) {
    let at = dir.path().to_path_buf();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let saw = seen.clone();
    let t = thread::spawn(move || {
        let (on, _) = common::hook();
        Holding::take(&at, on, &|h| {
            if let Some(h) = h {
                saw.lock().unwrap().push(h.address);
            }
        })
    });
    (t, seen)
}

/// This test's take of `a`, which must not wait.
fn open_here(dir: &Scratch) -> Holding {
    let (t, seen) = take_here(dir);
    let o = t.join().unwrap().unwrap();
    assert!(seen.lock().unwrap().is_empty(), "the take waited on {:?}", seen.lock().unwrap());
    o
}

/// Waits until the take has waited on a holder at least once, and
/// stays waiting for `more`.
fn waits(t: &thread::JoinHandle<Result<Holding, Error>>, seen: &Mutex<Vec<String>>, more: Duration) {
    let until = Instant::now() + Duration::from_secs(10);
    while seen.lock().unwrap().is_empty() {
        assert!(Instant::now() < until, "the take never waited");
        thread::sleep(Duration::from_millis(5));
    }
    thread::sleep(more);
    assert!(!t.is_finished(), "the take did not wait for its holder");
    assert!(seen.lock().unwrap().iter().all(|h| h == common::ADDRESS), "{:?}", seen.lock().unwrap());
}

/// A pid's state letter in `/proc`, or `None` once it is gone.
fn state(pid: u32) -> Option<char> {
    let stat = fs::read(format!("/proc/{pid}/stat")).ok()?;
    let stat = String::from_utf8_lossy(&stat);
    stat.get(stat.rfind(')')? + 2..)?.chars().next()
}

/// Waits until the child is in state `want`.
fn wait_for(pid: u32, want: char) {
    let until = Instant::now() + Duration::from_secs(10);
    while state(pid) != Some(want) {
        assert!(Instant::now() < until, "the child never came to state {want}: {:?}", state(pid));
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_live_child_holds_the_table_until_it_is_killed() {
    let dir = Scratch::new();
    let (mut child, mut out) = spawn(&dir, "hold");
    assert_eq!(said(&mut out), "held 1");
    let (t, seen) = take_here(&dir);
    waits(&t, &seen, Duration::from_nanos(2 * DIALS.lease_ns));
    child.kill().unwrap();
    child.wait().unwrap();
    let o = t.join().unwrap().unwrap();
    assert_eq!(o.n(), 2);
    o.release();
}

/// DISK 2.13, "When to take": a follower's take is woken as its holder's
/// process ends, here with half a minute between its own looks.
#[test]
fn a_follower_takes_the_table_as_its_holder_dies() {
    let (dir, hosts, halts) = (Scratch::new(), ports(2), Halts::default());
    let mut held = Proc::start_up(dir.path(), &hosts[..1], 0, &[]);
    let second = 1_000_000_000;
    let lease = Dials { lease_ns: 90 * second, touch_ns: 30 * second, poll_ns: 30 * second, ..Dials::SHELL };
    let s = Server::start(Opts { lease, ..opts_at(&dir, &hosts[1..], 0, &halts) }).unwrap();
    let n = open(&s, NAME);
    assert!(turn_until(&s, 10_000, |s| s.is_open(n)), "the server does not follow the holder");
    assert!(!leads(&s), "a follower leads");
    held.kill();
    assert!(turn_until(&s, 10_000, leads), "the follower does not take the table of a holder that died");
    assert!(halted(&halts).is_empty(), "{:?}", halted(&halts));
}

#[test]
fn a_zombie_child_is_gone() {
    let dir = Scratch::new();
    let (mut child, mut out) = spawn(&dir, "exit");
    assert_eq!(said(&mut out), "held 1");
    wait_for(child.id(), 'Z');
    let o = open_here(&dir);
    assert_eq!(o.n(), 2);
    o.release();
    child.wait().unwrap();
}

/// A process's name may be any bytes: Linux cuts a long one at 15, which
/// may be inside a letter. A child with such a name takes the table.
#[test]
fn a_child_whose_name_is_cut_inside_a_letter_takes_the_table() {
    let dir = Scratch::new();
    let (mut child, mut out) = spawn(&dir, "named");
    let said = said(&mut out);
    child.kill().unwrap();
    child.wait().unwrap();
    assert_eq!(said, "held 1");
}

/// `.4`: a holder that takes such a name and is then stopped past its
/// lease still lives, by its pid.
#[test]
fn a_stopped_child_whose_name_is_cut_inside_a_letter_holds_the_table() {
    let dir = Scratch::new();
    let (mut child, mut out) = spawn(&dir, "renamed");
    assert_eq!(said(&mut out), "held 1");
    assert!(Command::new("sh").args(["-c", &format!("kill -STOP {}", child.id())]).status().unwrap().success());
    wait_for(child.id(), 'T');
    let (t, seen) = take_here(&dir);
    waits(&t, &seen, Duration::from_nanos(2 * DIALS.lease_ns));
    child.kill().unwrap();
    child.wait().unwrap();
    t.join().unwrap().unwrap().release();
}

/// A pid no process can have: past the most Linux ever gives (2^22).
const NO_PID: u32 = 4_194_311;

#[test]
fn six_children_race_for_a_table_whose_holder_died_and_never_hold_at_once() {
    let dir = Scratch::new();
    let me = Me::read(&RealDisk).unwrap();
    // A record of a start that is gone, and its hold of both groups.
    let word = 0x00dd_00dd_00dd_00ddu64;
    let record = format!(
        "fero-lock 1 pid={NO_PID} start=1 boot={} ns={} host={} epoch=0 made=1700000000000000000 address={}\n",
        me.boot,
        me.ns,
        me.host,
        common::ADDRESS
    );
    fs::create_dir_all(dir.join("data/#log")).unwrap();
    fs::write(dir.join("data/#id"), [7; 16]).unwrap();
    common::plant(&dir, &format!("data/#log/{word:016x}"), &record, common::OLD);
    for g in 0..2 {
        fs::create_dir_all(dir.join(&format!("data/a/{g}"))).unwrap();
        common::plant(&dir, &format!("data/a/{g}/hold-1"), &::io::hold::hold_line(word, 1), common::OLD);
    }
    let mut kids: Vec<_> = (0..6).map(|_| spawn(&dir, "stress")).collect();
    let lines: Vec<String> = kids.iter_mut().map(|(_, out)| said(out)).collect();
    for (child, _) in &mut kids {
        child.wait().unwrap();
    }
    // Each holds alone, at a hold of its own above the dead one's. A make
    // that lands above a hold still empty gives that one's maker way
    // (`dir-lease.13`), so a number may go unheld.
    let mut held: Vec<u64> = lines
        .iter()
        .map(|l| l.strip_prefix("held ").and_then(|l| l.strip_suffix(" ok")).and_then(|n| n.parse().ok()))
        .collect::<Option<_>>()
        .unwrap_or_else(|| panic!("each child holds in its turn, one at a time: {lines:?}"));
    held.sort_unstable();
    held.dedup();
    assert!(held.len() == 6 && held[0] >= 2, "each child holds a hold of its own: {lines:?}");
    assert!(!dir.join("holding").exists(), "a holder's file left: {lines:?}");
}

#[test]
fn two_children_race_for_a_table_whose_holder_died_and_each_holds_in_turn() {
    let dir = Scratch::new();
    let (mut first, mut out) = spawn(&dir, "hold");
    assert_eq!(said(&mut out), "held 1");
    first.kill().unwrap();
    first.wait().unwrap();
    let (mut a, mut a_out) = spawn(&dir, "race");
    let (mut b, mut b_out) = spawn(&dir, "race");
    let mut lines = [said(&mut a_out), said(&mut b_out)];
    lines.sort();
    a.wait().unwrap();
    b.wait().unwrap();
    assert_eq!(lines, ["held 2", "held 3"]);
}
