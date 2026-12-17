//! The dir's lock between real processes (spec/SHELL.md 5.2 and 5.3; 2.4,
//! "As built at H2"), on real temporary dirs and the real `/proc`: a child
//! that holds the dir against this test until it is killed with `SIGKILL`;
//! a child left a zombie; two children racing for one stale lock.
//!
//! A child is this test binary run again on its test `child`, which does
//! nothing unless `IO_LEASE_CHILD` names a dir. It opens the dir, prints
//! `held <epoch>` or `refused <code>`, then, by `IO_LEASE_MODE`: `hold`
//! holds until it is killed; `exit` ends at once, the lock left behind;
//! `race` holds for a second, then releases and ends.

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
use ::io::lease::{stop_process, Error};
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
