//! `kept <hosts> <answered file> <dir 0> <dir 1> ...`: reads the dirs of a
//! cluster that stopped cleanly after kills and restarts (FRAME.md, check 3).
//!
//! - *Kept once*: each write `drive --answered` was answered for is in its
//!   resource's logs, at or below the lowest commit of the copies, exactly
//!   once, and in the group its partition belongs to.
//! - *Same copies*: a group's entries up to that commit are the same on every
//!   server, with no hole.
//! - *Replays*: each thread's tape of each life goes through the world's
//!   replay loop and gives the same steps.
//!
//! It prints a line a server and `ok kept ...`, or the first `FAIL kept` and
//! the exit status 1.

#[path = "../../../../crates/io/tests/common/replay.rs"]
#[allow(dead_code)]
mod replay;

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use io::dir::{self, Opts};
use io::disk::RealDisk;
use io::lease::{self, OnLost};
use io::names::Cluster;
use io::{boot, journal};
use kernel::{Row, RowBody};
use replay::{replay_dir, Replayed};

const PROJECT: &str = "shop";

/// Each index's term and batch of a group, and its highest commit.
type Log = (BTreeMap<u64, (u64, Vec<u8>)>, u64);

fn fail(why: &str) -> ! {
    println!("FAIL kept: {why}");
    std::process::exit(1)
}

fn rows(dir: &Path, hosts: &[&str], me: usize) -> Vec<Row> {
    let peer = Cluster::new(PROJECT, hosts, me).expect("kept: the cluster").mine().peer;
    let o = Opts { project: PROJECT.into(), peer, dials: lease::Dials::SHELL };
    let quiet: OnLost = Box::new(|_| {});
    let Ok(opened) = dir::open(Arc::new(RealDisk), dir, &o, quiet) else {
        fail(&format!("{} does not open", dir.display()))
    };
    let Ok(b) = boot::boot(&opened.retired, opened.life.member(), journal::Dials::SHELL.piece) else {
        fail(&format!("{} does not boot", dir.display()))
    };
    b.pieces.iter().flat_map(|p| p.rows.iter().cloned()).collect()
}

fn logs(rows: &[Row]) -> BTreeMap<([u8; 16], u16), Log> {
    let mut out: BTreeMap<([u8; 16], u16), Log> = BTreeMap::new();
    for r in rows {
        let (log, commit) = out.entry((r.group.resource, r.group.group)).or_default();
        match &r.body {
            RowBody::Entry { index, term, batch } => {
                log.insert(*index, (*term, batch.clone()));
            }
            RowBody::Cut { from } => drop(log.split_off(from)),
            RowBody::Hard { commit: c, .. } => *commit = (*commit).max(*c),
        }
    }
    out
}

/// Each `drive-<stream>-<number>` a batch holds.
fn tokens(b: &[u8], mut each: impl FnMut(&[u8])) {
    const LEN: usize = "drive-".len() + 16 + 1 + 10;
    let mut at = 0;
    while let Some(i) = b[at..].windows(6).position(|w| w == b"drive-") {
        let from = at + i;
        if let Some(t) = b.get(from..from + LEN) {
            each(t);
        }
        at = from + 6;
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [hosts, answered, dirs @ ..] = args.as_slice() else {
        eprintln!("usage: kept <hosts> <answered file> <dir>...");
        std::process::exit(2)
    };
    let hosts: Vec<&str> = hosts.split(',').collect();
    // The tapes first: opening a dir below starts a life of its own.
    for d in dirs {
        let lives = replay_dir(Path::new(d)).unwrap_or_else(|e| fail(&e));
        let (mut inputs, n) = (0, lives.len());
        for (epoch, r) in lives {
            match r {
                Replayed::Same(k) => inputs += k,
                other => fail(&format!("{d}: life {epoch}: {other:?}")),
            }
        }
        println!("replayed {n} tapes of {d}, {inputs} inputs, the same");
    }
    let all: Vec<_> = dirs.iter().enumerate().map(|(k, d)| logs(&rows(Path::new(d), &hosts, k))).collect();
    let mut held: BTreeMap<Vec<u8>, Vec<([u8; 16], u16)>> = BTreeMap::new();
    let (mut groups, mut entries) = (0, 0);
    for (g, (first, _)) in &all[0] {
        let Some(copies) = all.iter().map(|l| l.get(g)).collect::<Option<Vec<_>>>() else {
            fail(&format!("a server holds no log of group {} of a resource", g.1))
        };
        let lowest = copies.iter().map(|c| c.1).min().unwrap_or(0);
        let mine: Vec<_> = first.range(..=lowest).collect();
        if mine.len() as u64 != lowest {
            fail(&format!("group {} has a hole below {lowest}", g.1));
        }
        for (k, c) in copies.iter().enumerate().skip(1) {
            if !c.0.range(..=lowest).eq(mine.iter().copied()) {
                fail(&format!("group {} differs on server {k} up to {lowest}", g.1));
            }
        }
        for (_, (_, b)) in &mine {
            tokens(b, |t| held.entry(t.to_vec()).or_default().push(*g));
        }
        groups += 1;
        entries += lowest;
    }
    let text = std::fs::read_to_string(answered).expect("kept: the answered file");
    let mut n = 0u64;
    let mut lost = 0u64;
    for line in text.lines() {
        // `<resource> <partition> <token>`
        let v: Vec<&str> = line.split(' ').collect();
        let slot = wire::slot::slot_of(v[1].as_bytes(), 4095);
        let want = (kernel::resource_id(PROJECT, v[0]), slot / 2048);
        match held.get(v[2].as_bytes()).map(Vec::as_slice) {
            Some([g]) if *g == want => {}
            Some(at) => fail(&format!(
                "{line} is held {} times, or in another group: {:?}",
                at.len(),
                at.iter().map(|g| g.1).collect::<Vec<_>>()
            )),
            None => {
                lost += 1;
                if lost < 4 {
                    println!("not held: {line}");
                }
            }
        }
        n += 1;
    }
    if lost > 0 || n == 0 {
        fail(&format!("{lost} of {n} answered writes are not held"));
    }
    if let Some((t, at)) = held.iter().find(|(_, at)| at.len() > 1) {
        fail(&format!("{} is held {} times", String::from_utf8_lossy(t), at.len()));
    }
    println!("ok kept: {n} answered writes, each once, of {} held; {groups} groups, {entries} entries, the same on {} servers", held.len(), all.len());
}
