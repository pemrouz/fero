//! The dir's lock between real processes (spec/SHELL.md 5.2 and 5.3; 2.4,
//! "As built at H2" and "H2's review fixes"), on real temporary dirs and the
//! real `/proc`: a child that holds the dir against this test until it is
//! killed with `SIGKILL`; a child left a zombie; two children racing for
//! one stale lock; six children racing for a stale lock and a stale marker,
//! never two holding at once.
//!
//! A child is this test binary run again on its test `child`, which does
//! nothing unless `IO_LEASE_CHILD` names a dir. It opens the dir, prints
//! `held <epoch>` or `refused <code>`, then, by `IO_LEASE_MODE`: `hold`
//! holds until it is killed; `exit` ends at once, the lock left behind;
//! `race` holds for a second, then releases and ends. `stress` prints only
//! once it has held: it makes the file `holding` in the dir, a name only a
//! holder makes and which it removes before it releases, so a second holder
//! at the same time fails to make it; it prints `held <epoch> ok`, or
//! `held <epoch> double` if `holding` was there.

mod common;

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use ::io::dir::{self, Opened};
use ::io::disk::{Disk, RealDisk};
use ::io::lease::{stop_process, Error, Me};
use common::{opts, Scratch};

/// The child's side: see the module's page.
#[test]
fn child() {
    let Some(at) = std::env::var_os("IO_LEASE_CHILD") else { return };
    let mode = std::env::var("IO_LEASE_MODE").unwrap_or_default();
    let disk: Arc<dyn Disk> = Arc::new(RealDisk);
    let r = dir::open(disk, Path::new(&at), &opts(), stop_process());
    let mut out = std::io::stdout();
    let o = match r {
        Ok(o) if mode == "stress" => o,
        Ok(o) => {
            writeln!(out, "held {}", o.life.epoch()).unwrap();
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
            let epoch = o.life.epoch();
            o.life.release().unwrap();
            writeln!(out, "held {epoch} {}", if alone { "ok" } else { "double" }).unwrap();
        }
        "race" => {
            thread::sleep(Duration::from_secs(1));
            o.life.release().unwrap();
        }
        _ => {
            thread::sleep(Duration::from_secs(30));
            std::process::exit(1)
        }
    }
}

/// A child on `dir` in `mode`, and what it said: `held <epoch>` or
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

fn open_here(dir: &Scratch) -> Result<Opened, Error> {
    let (on, _) = common::hook();
    dir::open(Arc::new(RealDisk), dir.path(), &opts(), on)
}

/// A pid's state letter in `/proc`, or `None` once it is gone.
fn state(pid: u32) -> Option<char> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    stat.get(stat.rfind(')')? + 2..)?.chars().next()
}

#[test]
fn a_live_child_holds_the_dir_until_it_is_killed() {
    let dir = Scratch::new();
    let (mut child, mut out) = spawn(&dir, "hold");
    assert_eq!(said(&mut out), "held 1");
    let r = open_here(&dir);
    assert!(common::held_off(&r), "taken from a live child: {}", common::shown(&r));
    child.kill().unwrap();
    child.wait().unwrap();
    let o = open_here(&dir).unwrap();
    assert_eq!(o.life.epoch(), 2);
    assert_eq!(o.retired.iter().map(|r| (r.epoch(), r.bound())).collect::<Vec<_>>(), [(1, Some(0))]);
    assert!(o.life.release().unwrap());
}

#[test]
fn a_zombie_child_is_stale() {
    let dir = Scratch::new();
    let (mut child, mut out) = spawn(&dir, "exit");
    assert_eq!(said(&mut out), "held 1");
    let pid = child.id();
    let until = Instant::now() + Duration::from_secs(10);
    while state(pid) != Some('Z') {
        assert!(Instant::now() < until, "the child never became a zombie: {:?}", state(pid));
        thread::sleep(Duration::from_millis(5));
    }
    let o = open_here(&dir).unwrap();
    assert_eq!(o.life.epoch(), 2);
    assert!(o.life.release().unwrap());
    child.wait().unwrap();
}

/// A pid no process can have: past the most Linux ever gives (2^22).
const NO_PID: u32 = 4_194_311;

#[test]
fn six_children_race_for_a_stale_lock_and_marker_and_never_hold_at_once() {
    let dir = Scratch::new();
    let me = Me::read(&RealDisk).unwrap();
    let line = |head: &str, epoch: u64| {
        format!(
            "{head} pid={NO_PID} start=1 boot={} ns={} host={} epoch={epoch} made=1700000000000000000\n",
            me.boot, me.ns, me.host
        )
    };
    common::plant(&dir, "lock", &line("fero-lock 1", 3), common::OLD);
    common::plant(&dir, "takeover", &line("fero-takeover 1", 4), common::OLD);
    let mut kids: Vec<_> = (0..6).map(|_| spawn(&dir, "stress")).collect();
    let mut lines: Vec<String> = kids.iter_mut().map(|(_, out)| said(out)).collect();
    for (child, _) in &mut kids {
        child.wait().unwrap();
    }
    lines.sort();
    assert!(lines.iter().all(|l| l == "refused 122" || (l.starts_with("held ") && l.ends_with(" ok"))), "{lines:?}");
    assert!(lines.iter().any(|l| l.starts_with("held ")), "none held: {lines:?}");
    assert!(!dir.join("takeover").exists() && !dir.join("lock").exists(), "a marker or a lock left: {lines:?}");
}

#[test]
fn two_children_race_for_a_stale_lock_and_one_holds() {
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
    assert!(lines[0].starts_with("held ") && lines[1] == "refused 122", "{lines:?}");
}
