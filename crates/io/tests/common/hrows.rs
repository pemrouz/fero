//! The disk form's rows (spec/DISK.md 5, "Rows tables"): servers of this
//! process sharing one root over `FaultDisk`, the take killed and held up
//! at each point, `data/` deleted under them, each order of the look and
//! of the deletes, and the root read back with no server (2.11). Every
//! answered write must be in what the root keeps; a beaten holder answers
//! nothing more.
//!
//! The runner is `tests/holds.rs`; [`LOOK_ROWS`] and [`fresh::FRESH_ROWS`],
//! the ones a marker's off form must turn red, run in `plants.rs` too.

use std::fmt::Debug;
use std::fs;
use std::io;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use ::io::disk::{Disk, Op, RealDisk};
use ::io::journal;
use ::io::kthread;
use ::io::lease::Dials;
use ::io::line::TAKE_ROOM;
use ::io::load::{self, Load};
use ::io::room::Room;
use ::io::root;
use ::io::server::{Opts, Server};
use ::io::tape::Threads;

use super::bare::{logs, tokens};
use super::calls::takes;
use super::fault::{FaultDisk, Keep, Pause, Who, World};
use super::server::{halted, leads, open, ports, Halts};
use super::{take_table, who, who_ns2, Row, Scratch, DIALS};
use crate::check;

pub mod follow;
pub mod fresh;
pub mod full;
pub mod give;
pub mod left;
pub mod lost;
pub mod sweeps;
pub mod takers;

pub const HOLD_ROWS: &[(&str, Row)] = &[
    ("a_second_server_waits_and_takes_when_the_first_dies", a_second_server_waits_and_takes_when_the_first_dies),
    ("a_take_killed_at_each_call_loses_no_answered_write", a_take_killed_at_each_call_loses_no_answered_write),
    (
        "a_take_cut_by_power_at_each_call_loses_no_answered_write",
        a_take_cut_by_power_at_each_call_loses_no_answered_write,
    ),
    ("a_taker_held_up_between_list_and_make_gives_way", a_taker_held_up_between_list_and_make_gives_way),
    (
        "a_table_lost_and_taken_again_by_one_server_reads_no_old_line",
        a_table_lost_and_taken_again_by_one_server_reads_no_old_line,
    ),
    ("a_hung_holder_that_wakes_answers_nothing_more", a_hung_holder_that_wakes_answers_nothing_more),
    ("a_beaten_holder_at_rest_loses_its_table", a_beaten_holder_at_rest_loses_its_table),
    (
        "two_places_of_one_hosts_list_on_one_root_are_refused_by_name",
        two_places_of_one_hosts_list_on_one_root_are_refused_by_name,
    ),
    ("data_deleted_under_a_live_server_stops_it", data_deleted_under_a_live_server_stops_it),
    ("data_moved_aside_under_a_live_server_stops_it", data_moved_aside_under_a_live_server_stops_it),
    (
        "rm_rf_data_log_first_under_two_servers_leaves_no_answer",
        rm_rf_data_log_first_under_two_servers_leaves_no_answer,
    ),
    (
        "rm_rf_data_tables_first_under_two_servers_leaves_no_answer",
        rm_rf_data_tables_first_under_two_servers_leaves_no_answer,
    ),
    ("one_table_s_folder_deleted_loses_that_table_alone", one_table_s_folder_deleted_loses_that_table_alone),
    ("each_order_of_the_look_and_the_deletes_gives_way", each_order_of_the_look_and_the_deletes_gives_way),
    ("a_create_whose_look_fails_takes_the_table_again", a_create_whose_look_fails_takes_the_table_again),
    ("an_idle_group_beside_a_busy_one_keeps_the_log_bounded", an_idle_group_beside_a_busy_one_keeps_the_log_bounded),
    ("a_missing_file_found_once_gives_way", a_missing_file_found_once_gives_way),
    ("a_missing_file_found_twice_stops_the_table_broken", a_missing_file_found_twice_stops_the_table_broken),
];

/// The rows that turn red with a part of the look off, or of what a table
/// lost needs (`plants.rs`).
pub const LOOK_ROWS: &[(&str, Row)] = &[
    (
        "a_table_lost_and_taken_again_by_one_server_reads_no_old_line",
        a_table_lost_and_taken_again_by_one_server_reads_no_old_line,
    ),
    ("a_hung_holder_that_wakes_answers_nothing_more", a_hung_holder_that_wakes_answers_nothing_more),
    ("a_beaten_holder_at_rest_loses_its_table", a_beaten_holder_at_rest_loses_its_table),
    (
        "two_places_of_one_hosts_list_on_one_root_are_refused_by_name",
        two_places_of_one_hosts_list_on_one_root_are_refused_by_name,
    ),
    ("each_order_of_the_look_and_the_deletes_gives_way", each_order_of_the_look_and_the_deletes_gives_way),
];

/// The table most rows use, and the other one.
const TABLE: &str = "orders";
const OTHER: &str = "stock";

/// The stream of the first holder's writes.
const FIRST: u64 = 0xa1;

/// A hold's line, as SHAPES 6.1 gives it (DISK 3), for a hold made by hand.
fn hold_line(word: &str) -> String {
    format!("fero-hold 1 word={word} made=1700000000000000000\n")
}

/// A word no server start of the root has: its start has no record, so it
/// counts as gone (DISK 2.2).
const NOBODY: &str = "00000000000000aa";

// The tree (DISK 2.1).

/// Group `g`'s folder of `table`.
fn group(root: &Path, table: &str, g: u16) -> PathBuf {
    root.join("data").join(table).join(g.to_string())
}

/// The numbers of group `g`'s holds, lowest first.
fn holds(root: &Path, table: &str, g: u16) -> Vec<u64> {
    let mut out: Vec<u64> = fs::read_dir(group(root, table, g))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().to_str()?.strip_prefix("hold-")?.parse().ok())
        .collect();
    out.sort_unstable();
    out
}

/// Group `g`'s highest hold.
fn top(root: &Path, table: &str, g: u16) -> Option<u64> {
    holds(root, table, g).last().copied()
}

/// The word hold `n` of group `g` names.
fn hold_word(root: &Path, table: &str, g: u16, n: u64) -> Result<String, String> {
    let file = group(root, table, g).join(format!("hold-{n}"));
    let text = fs::read_to_string(&file)
        .map_err(|e| format!("no {}: {e} (the tree is not the disk form's)", rel(root, &file)))?;
    let word = text.split_whitespace().find_map(|w| w.strip_prefix("word=")).map(str::to_string);
    word.ok_or_else(|| format!("{} names no word: {text:?}", rel(root, &file)))
}

/// Whether hold `n` of group `g` was let go: its second line (DISK 3).
fn let_go(root: &Path, table: &str, g: u16, n: u64) -> bool {
    upto(root, table, g, n).is_some()
}

/// The `upto` of hold `n`'s let-go line, if it was let go.
fn upto(root: &Path, table: &str, g: u16, n: u64) -> Option<u64> {
    let text = fs::read_to_string(group(root, table, g).join(format!("hold-{n}"))).unwrap_or_default();
    let line = text.lines().nth(1).filter(|l| l.starts_with("let-go "))?;
    line.split_once(" upto=")?.1.parse().ok()
}

/// The chain number of the last line the start of `word` wrote, or 0.
fn last_line(root: &Path, word: &str) -> Result<u64, String> {
    let w = u64::from_str_radix(word, 16).map_err(|e| format!("the word {word}: {e}"))?;
    let log = root.join("data").join("#log");
    let journal = ::io::tape::Trace::journal(&RealDisk, &log, 1, w).map_err(|e| format!("the log of {word}: {e}"))?;
    let rows = journal.map(|j| j.2).unwrap_or_default();
    Ok(rows.last().and_then(|raw| wire::Reader::new(raw).log_row().ok()).map_or(0, |r| r.chain))
}

/// The server starts' records in `data/#log/`: each name that is a bare word.
fn records(root: &Path) -> Vec<String> {
    let mut out: Vec<String> = fs::read_dir(root.join("data").join("#log"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n.len() == 16 && n.bytes().all(|b| b.is_ascii_hexdigit()))
        .collect();
    out.sort();
    out
}

/// The log segments of `word`: `<word>-<chain>`.
fn segments(root: &Path, word: &str) -> Vec<PathBuf> {
    let log = root.join("data").join("#log");
    let mut out: Vec<PathBuf> = fs::read_dir(&log)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            name.strip_prefix(word)
                .and_then(|r| r.strip_prefix('-'))
                .is_some_and(|c| c.bytes().all(|b| b.is_ascii_digit()))
        })
        .map(|e| e.path())
        .collect();
    out.sort();
    out
}

/// A hold made by hand, as a taker of `word` makes it.
fn plant_hold(root: &Path, table: &str, g: u16, n: u64, word: &str) -> Result<(), String> {
    let file = group(root, table, g).join(format!("hold-{n}"));
    fs::write(&file, hold_line(word)).map_err(|e| format!("{}: {e}", rel(root, &file)))
}

fn rel(root: &Path, p: &Path) -> String {
    p.strip_prefix(root).unwrap_or(p).display().to_string()
}

/// A copy of the folder `from`, a fresh scratch.
fn copied(from: &Path) -> Result<Scratch, String> {
    fn walk(from: &Path, to: &Path) -> io::Result<()> {
        fs::create_dir_all(to)?;
        for e in fs::read_dir(from)? {
            let e = e?;
            let (src, dst) = (e.path(), to.join(e.file_name()));
            if e.file_type()?.is_dir() {
                walk(&src, &dst)?;
            } else if e.file_type()?.is_file() {
                fs::copy(&src, &dst)?;
            }
        }
        Ok(())
    }
    let s = Scratch::new();
    walk(from, s.path()).map_err(|e| format!("a copy of the root: {e}"))?;
    Ok(s)
}

// The servers.

/// A server of the root: its disk, its address, its pid and what it
/// stopped with.
struct Up {
    s: Server,
    disk: Arc<FaultDisk>,
    host: String,
    pid: u32,
    halts: Halts,
}

impl Up {
    /// Whether it answered the open numbered `n` and leads both groups. No,
    /// for one whose kernel thread stopped as it was asked, which panics.
    fn holds(&self, n: u64) -> bool {
        self.s.is_open(n) && catch_unwind(AssertUnwindSafe(|| leads(&self.s))).unwrap_or(false)
    }

    /// Whether it leads group `g`.
    fn leads(&self, g: usize) -> bool {
        self.s.stats().leads[g].load(Ordering::Acquire)
    }

    fn stopped(&self) -> Vec<String> {
        halted(&self.halts)
    }

    /// A clean stop: whether it let its holds go.
    fn stop(self) -> bool {
        self.s.stop()
    }

    /// Killed: every later disk call fails, and its pid is gone.
    fn die(self, world: &World) {
        self.disk.kill();
        world.kill(self.pid);
        drop(self.s);
    }
}

/// A server of one on the root at `root`, on `disk`, woken on `main`: what
/// ships, with a short lease, its stops kept in its halts.
fn start_on(
    root: &Path,
    disk: &Arc<FaultDisk>,
    pid: u32,
    what: (journal::Dials, Threads),
    main: thread::Thread,
) -> Result<Up, String> {
    start_at(root, disk, pid, (&ports(1), 0), (DIALS, what.0, what.1), main)
}

/// [`start_on`], at place `me` of `hosts`, with the lease's dials `lease`.
fn start_at(
    root: &Path,
    disk: &Arc<FaultDisk>,
    pid: u32,
    (hosts, me): (&[String], usize),
    (lease, dials, threads): (Dials, journal::Dials, Threads),
    main: thread::Thread,
) -> Result<Up, String> {
    let halts: Halts = Arc::default();
    let (h, l) = (Arc::clone(&halts), Arc::clone(&halts));
    let o = Opts {
        disk: Arc::clone(disk) as Arc<dyn Disk>,
        lease,
        journal: dials,
        threads,
        wake: Some(kthread::unpark(main)),
        on_lost: Box::new(move |r| l.lock().unwrap_or_else(PoisonError::into_inner).push(format!("{r}"))),
        halt: Box::new(move |x| h.lock().unwrap_or_else(PoisonError::into_inner).push(format!("{x:?}"))),
        ..Opts::new("shop".into(), hosts.to_vec(), me, root.to_path_buf())
    };
    let s = Server::start(o).map_err(|e| format!("a server start on a root another server shares is refused: {e}"))?;
    Ok(Up { s, disk: Arc::clone(disk), host: hosts[me].clone(), pid, halts })
}

/// A server of the root, started and woken on this thread.
fn start(root: &Path, disk: &Arc<FaultDisk>, pid: u32) -> Result<Up, String> {
    start_on(root, disk, pid, (journal::Dials::SHELL, Threads::One), thread::current())
}

/// Opens the table on `up`, whose disk goes at some call, until it went or
/// the server holds the table. One may have ended before it is asked.
fn till_down(up: &Up) {
    if let Ok(n) = catch_unwind(AssertUnwindSafe(|| open(&up.s, TABLE))) {
        let _ = turn(&[up], 2_000, || up.disk.down() || up.holds(n));
    }
}

/// The same with segments of 1 MiB, for a disk that keeps what it was given
/// (`track`), which reads each file whole at each flush.
fn small(root: &Path, disk: &Arc<FaultDisk>, pid: u32) -> Result<Up, String> {
    let dials = journal::Dials {
        segment: 1 << 20,
        margin: 128 << 10,
        cap: 64 << 10,
        row: 128 << 10,
        piece: 1 << 20,
        save: 64 << 20,
    };
    start_on(root, disk, pid, (dials, Threads::One), thread::current())
}

/// A server of the root started on a thread of its own, its open of
/// `TABLE` made there too, so a pause in its take holds up that thread
/// alone.
fn start_off(root: &Path, disk: &Arc<FaultDisk>, pid: u32) -> JoinHandle<Result<(Up, u64), String>> {
    let (root, disk, main) = (root.to_path_buf(), Arc::clone(disk), thread::current());
    thread::spawn(move || {
        let u = start_on(&root, &disk, pid, (journal::Dials::SHELL, Threads::One), main)?;
        let n = open(&u.s, TABLE);
        Ok((u, n))
    })
}

fn joined(h: JoinHandle<Result<(Up, u64), String>>) -> Result<(Up, u64), String> {
    h.join().map_err(|_| "a server's start panicked".to_string())?
}

/// The main thread of each server not stopped, at most `ms`, until `what`
/// holds: whether it did. A turn on a server whose threads stopped
/// panics, which counts as no turn.
fn turn(ups: &[&Up], ms: u64, what: impl Fn() -> bool) -> bool {
    let mut room = Room::new(TAKE_ROOM);
    let end = Instant::now() + Duration::from_millis(ms);
    loop {
        for u in ups {
            if u.stopped().is_empty() && u.s.woke() {
                let _ = catch_unwind(AssertUnwindSafe(|| u.s.turn(&mut room)));
            }
        }
        if what() {
            return true;
        }
        if Instant::now() >= end {
            return false;
        }
        thread::park_timeout(Duration::from_millis(5));
    }
}

/// A server that held `TABLE`, answered `n` writes of stream `FIRST` and
/// was killed: the root, and the writes answered.
fn a_dead_holder(world: &Arc<World>, pid: u32, n: usize) -> Result<(Scratch, Vec<u64>), String> {
    let root = Scratch::new();
    let d = FaultDisk::new(who(pid), world);
    let a = start(root.path(), &d, pid)?;
    let na = open(&a.s, TABLE);
    check!(turn(&[&a], 10_000, || a.holds(na)), "the first server never holds the table");
    let w = Writer::new(&a.host, TABLE, FIRST, 0);
    check!(turn(&[&a], 10_000, || w.count() >= n), "the first server answers {} of {n} writes", w.count());
    let answered = w.end();
    hold_word(root.path(), TABLE, 0, 1)?;
    a.die(world);
    Ok((root, answered))
}

// The writes.

/// A load of one table on a thread of its own, against one server: what
/// it was answered, as it goes.
struct Writer {
    stream: u64,
    answered: Arc<Mutex<Vec<u64>>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Writer {
    /// Writes of `bytes` each (0: the load's own) into group 0's half.
    fn new(host: &str, table: &str, stream: u64, bytes: usize) -> Writer {
        Writer::among(&[host.to_string()], table, stream, bytes)
    }

    /// The same, sent on among `hosts` as they say.
    fn among(hosts: &[String], table: &str, stream: u64, bytes: usize) -> Writer {
        let mut o = load::Opts::new("shop", hosts, table, stream);
        o.window = 32;
        o.bytes = bytes;
        let (answered, stop) = (Arc::<Mutex<Vec<u64>>>::default(), Arc::new(AtomicBool::new(false)));
        let (a, s) = (Arc::clone(&answered), Arc::clone(&stop));
        let thread = thread::spawn(move || {
            let mut l = Load::new(o);
            let mut k = 1;
            while !s.load(Ordering::Acquire) {
                if l.run(k, &s, false).is_err() {
                    thread::sleep(Duration::from_millis(20));
                } else {
                    k += 1;
                }
                *a.lock().unwrap_or_else(PoisonError::into_inner) = l.done().iter().map(|&(n, _)| n).collect();
            }
        });
        Writer { stream, answered, stop, thread: Some(thread) }
    }

    fn count(&self) -> usize {
        self.answered.lock().unwrap_or_else(PoisonError::into_inner).len()
    }

    /// Stops it: every write it was answered.
    fn end(mut self) -> Vec<u64> {
        self.stop.store(true, Ordering::Release);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        self.answered.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

/// The writes `w` was answered, while a flush of `up` is held: an answer given
/// before it may still be on its way, so each has time to come in.
fn answered_by_now(up: &Up, w: &Writer) -> usize {
    let _ = turn(&[up], 100, || false);
    w.count()
}

/// Runs `one` on each job, four at a time: what the first that fails says.
fn each<J: Debug + Sync>(jobs: &[J], one: impl Fn(&J) -> Result<(), String> + Sync) -> Result<(), String> {
    let next = AtomicUsize::new(0);
    let work = || {
        while let Some(job) = jobs.get(next.fetch_add(1, Ordering::AcqRel)) {
            let said = catch_unwind(AssertUnwindSafe(|| one(job))).unwrap_or_else(|_| Err("it panicked".into()));
            said.map_err(|e| format!("{job:?}: {e}"))?;
        }
        Ok(())
    };
    thread::scope(|s| {
        let runs: Vec<_> = (0..4).map(|_| s.spawn(work)).collect();
        runs.into_iter().try_for_each(|r| r.join().map_err(|_| "a run panicked".to_string())?)
    })
}

/// Every answered write of each stream is in what the root keeps of
/// `table`, read with no server on it (DISK 2.11). A write sent again
/// may be kept twice; its id keeps it from counting twice.
fn kept(root: &Path, table: &str, answered: &[(u64, Vec<u64>)]) -> Result<(), String> {
    let rows = root::read(&RealDisk, root, table).map_err(|e| format!("the root does not read with no server: {e}"))?;
    let logs = logs(&rows);
    for (stream, done) in answered {
        let kept = tokens(*stream, logs.values().flat_map(|(log, _)| log.values().map(|(_, b)| b.as_slice())));
        let lost: Vec<u64> = done.iter().filter(|n| !kept.contains_key(n)).copied().collect();
        check!(
            lost.is_empty(),
            "{} of {} answered writes of stream {stream:x} are not kept, the first {:?}",
            lost.len(),
            done.len(),
            lost.first()
        );
    }
    Ok(())
}

// The rows.

/// DISK 2.10: an open of a table a live server holds waits; the second
/// server takes it the moment the first dies, and its open goes on. The
/// table keeps its id, and a clean stop lets the hold go.
fn a_second_server_waits_and_takes_when_the_first_dies() -> Result<(), String> {
    let root = Scratch::new();
    let world = World::new();
    let da = FaultDisk::new(who(41), &world);
    let a = start(root.path(), &da, 41)?;
    let na = open(&a.s, TABLE);
    check!(turn(&[&a], 10_000, || a.holds(na)), "the first server never holds the table");
    let w = Writer::new(&a.host, TABLE, FIRST, 0);
    check!(turn(&[&a], 10_000, || w.count() >= 20), "the first server answers {} of 20 writes", w.count());
    let id = a.s.opened_id(TABLE);
    check!(top(root.path(), TABLE, 0) == Some(1), "group 0's holds are {:?}, not hold-1", holds(root.path(), TABLE, 0));
    let b = start(root.path(), &FaultDisk::after(&da, who(42)), 42)?;
    let nb = open(&b.s, TABLE);
    check!(
        !turn(&[&a, &b], 1_000, || b.s.is_open(nb)),
        "the second server's open answered while the first holds the table"
    );
    let answered = w.end();
    a.die(&world);
    check!(turn(&[&b], 5_000, || b.holds(nb)), "the second server never takes the table once the first died");
    for g in 0..2 {
        check!(
            top(root.path(), TABLE, g) == Some(2),
            "group {g}'s highest hold is {:?}, not 2",
            top(root.path(), TABLE, g)
        );
    }
    check!(
        b.s.opened_id(TABLE) == id,
        "the table's id changed with its holder: {id:?}, then {:?}",
        b.s.opened_id(TABLE)
    );
    let word = hold_word(root.path(), TABLE, 0, 2)?;
    check!(b.stop(), "the second server's stop is not clean");
    check!(let_go(root.path(), TABLE, 0, 2), "a clean stop leaves hold-2 not let go");
    check!(!records(root.path()).contains(&word), "a clean stop leaves its record log/{word}");
    // Its let-go names the last line it wrote, flushed at the stop, so a
    // reader misses none of them (DISK 2.6).
    let last = last_line(root.path(), &word)?;
    for g in 0..2 {
        let to = upto(root.path(), TABLE, g, 2);
        check!(to == Some(last), "group {g}'s let-go is up to {to:?}, its start's last line {last}");
    }
    kept(root.path(), TABLE, &[(FIRST, answered)])
}

/// DISK 5: each step of the take killed at each point. A server start
/// and take killed at any call leaves a root the next server takes, with
/// every answered write. The calls are counted on a copy first.
fn a_take_killed_at_each_call_loses_no_answered_write() -> Result<(), String> {
    each_call(false)
}

/// The same with the machine's power cut at each call, what was not
/// flushed lost; the next server runs in the next boot.
fn a_take_cut_by_power_at_each_call_loses_no_answered_write() -> Result<(), String> {
    each_call(true)
}

fn each_call(power: bool) -> Result<(), String> {
    let world = World::new();
    let (template, answered) = a_dead_holder(&world, 41, 30)?;
    let probe = copied(template.path())?;
    let d = FaultDisk::new(who(42), &world);
    let b = start(probe.path(), &d, 42)?;
    let nb = open(&b.s, TABLE);
    check!(turn(&[&b], 5_000, || b.holds(nb)), "a server never takes a dead holder's table");
    let calls = d.calls();
    b.die(&world);
    // From the server start's first call, its record's write included.
    each(&(0..calls).collect::<Vec<_>>(), |&k| {
        let root = copied(template.path())?;
        let w = World::new();
        let d = FaultDisk::new(who(43), &w);
        if power {
            d.cut_at_call(k, Keep::Nothing);
        } else {
            d.crash_at_call(k);
        }
        if let Ok(b) = start(root.path(), &d, 43) {
            till_down(&b);
            b.die(&w);
        }
        let before = records(root.path());
        let c = if power {
            let next = Who { boot: "boot-b".into(), ..who(44) };
            start(root.path(), &FaultDisk::after(&d, next), 44)
        } else {
            start(root.path(), &FaultDisk::new(who(44), &w), 44)
        }?;
        let n = open(&c.s, TABLE);
        check!(turn(&[&c], 5_000, || c.holds(n)), "the next server never holds the table");
        let word = records(root.path()).into_iter().find(|w| !before.contains(w));
        check!(word.is_some(), "the next server wrote no record in data/#log");
        check!(c.stop(), "the next server's stop is not clean");
        for g in 0..2 {
            let t = top(root.path(), TABLE, g).unwrap_or(0);
            check!(let_go(root.path(), TABLE, g, t), "group {g}'s hold-{t} is not the next server's");
        }
        check!(
            word.is_some_and(|w| !records(root.path()).contains(&w)),
            "the next server's clean stop left its record"
        );
        kept(root.path(), TABLE, &[(FIRST, answered.clone())])
    })
}

/// DISK 2.3, step 1 (`names.py`): B lists `hold-1` and is held up before
/// it makes `hold-2`. Meanwhile C takes 2 and lets it go, D takes 3, and
/// the old holds go, lowest first. B's make of `hold-2` then works, and
/// its second list finds `hold-3`: B gives way, and takes once D dies.
fn a_taker_held_up_between_list_and_make_gives_way() -> Result<(), String> {
    let world = World::new();
    let (root, first) = a_dead_holder(&world, 41, 10)?;
    let r = root.path();
    let db = FaultDisk::new(who(42), &world);
    let held = db.pause(&[Op::HardLink], "hold-2");
    let b = start_off(r, &db, 42);
    check!(held.arrived(), "B never came to make hold-2");
    let c = start(r, &FaultDisk::new(who(43), &world), 43)?;
    let nc = open(&c.s, TABLE);
    check!(turn(&[&c], 5_000, || c.holds(nc)), "C never takes hold-2 while B waits to make it");
    check!(c.stop(), "C's stop is not clean");
    let d = start(r, &FaultDisk::new(who(44), &world), 44)?;
    let nd = open(&d.s, TABLE);
    check!(turn(&[&d], 5_000, || d.holds(nd)), "D never takes hold-3");
    for g in 0..2 {
        for n in 1..=2 {
            let _ = fs::remove_file(group(r, TABLE, g).join(format!("hold-{n}")));
        }
    }
    let w = Writer::new(&d.host, TABLE, 0xd4, 0);
    held.go();
    let (b, nb) = joined(b)?;
    check!(
        !turn(&[&b, &d], 1_000, || b.s.is_open(nb)),
        "B, its hold-2 made below D's hold-3, holds the table beside D"
    );
    check!(turn(&[&b, &d], 5_000, || w.count() >= 10), "D answers {} of 10 writes after B's late make", w.count());
    check!(d.holds(nd), "D no longer holds the table");
    let answered = w.end();
    d.die(&world);
    check!(turn(&[&b], 5_000, || b.holds(nb)), "B's open never goes on once D died");
    check!(top(r, TABLE, 0) == Some(4), "B holds group 0 at {:?}, not hold-4", top(r, TABLE, 0));
    check!(b.stop(), "B's stop is not clean");
    kept(r, TABLE, &[(FIRST, first), (0xd4, answered)])
}

/// DISK 2.4 (`ranges.py`): a server loses its table while lines of its
/// hold are still queued for the journal, and takes it again. Its new
/// range begins after what is queued, so the next reader finds no old
/// line inside it, and every answered write. On one kernel thread, and
/// with one a group.
fn a_table_lost_and_taken_again_by_one_server_reads_no_old_line() -> Result<(), String> {
    for threads in [Threads::One, Threads::Group] {
        lost_and_taken_again(threads).map_err(|e| format!("{threads:?}: {e}"))?;
    }
    Ok(())
}

fn lost_and_taken_again(threads: Threads) -> Result<(), String> {
    let root = Scratch::new();
    let r = root.path();
    let world = World::new();
    let d = FaultDisk::new(who(41), &world);
    let a = start_on(r, &d, 41, (journal::Dials::SHELL, threads), thread::current())?;
    let na = open(&a.s, TABLE);
    check!(turn(&[&a], 10_000, || a.holds(na)), "the server never holds the table");
    let word = hold_word(r, TABLE, 0, 1)?;
    let w = Writer::new(&a.host, TABLE, FIRST, 0);
    check!(turn(&[&a], 10_000, || w.count() >= 10), "the server answers {} of 10 writes", w.count());
    // Another writer's lines wait on the journal's queue behind a held
    // flush. A hold above the server's, of a start with no record, takes the
    // table from it; the journal says so after that flush, and is held up
    // again before it takes the lines in.
    let flush = d.pause(&[Op::SyncData], &format!("{word}-*"));
    check!(turn(&[&a], 2_000, || flush.try_arrived()), "the journal never came to a flush");
    let late = Writer::new(&a.host, TABLE, 0xb1, 0);
    let _ = turn(&[&a], 100, || false);
    plant_hold(r, TABLE, 0, 2, NOBODY)?;
    let before = d.pause(&[Op::Free], &format!("{word}-*"));
    flush.go();
    check!(turn(&[&a], 2_000, || !leads(&a.s)), "the server leads on under a higher hold");
    let (first, late) = (w.end(), late.end());
    check!(before.arrived() && late.is_empty(), "the queued lines were taken in");
    let _ = turn(&[&a], 200, || false);
    before.go();
    check!(turn(&[&a], 5_000, || a.holds(na)), "the server never takes the table again above a gone start's hold");
    check!(top(r, TABLE, 0) == Some(3), "group 0's highest hold is {:?}, not 3", top(r, TABLE, 0));
    let rows = root::read(&RealDisk, r, TABLE).map_err(|e| format!("the root does not read: {e}"))?;
    for ((_, g), (log, _)) in logs(&rows) {
        let terms: Vec<u64> = log.values().map(|e| e.0).collect();
        check!(terms.is_sorted(), "group {g}'s log holds old lines after its new leader's: terms {terms:?}");
    }
    let w = Writer::new(&a.host, TABLE, 0xc1, 0);
    check!(turn(&[&a], 5_000, || w.count() >= 10), "the server answers no writes once it took the table again");
    let answered = w.end();
    check!(a.stop(), "the server's stop is not clean");
    kept(r, TABLE, &[(FIRST, first), (0xc1, answered)])?;
    let c = start(r, &FaultDisk::new(who(42), &world), 42)?;
    let nc = open(&c.s, TABLE);
    check!(turn(&[&c], 5_000, || c.holds(nc)), "the next server's restore of the table never ends");
    Ok(())
}

/// DISK 2.6: A, judged by its touch, hangs past its lease with a flush
/// held up and answers waiting; B takes the table; A wakes. Its look
/// finds `hold-2`, so it answers none of the writes it was writing.
fn a_hung_holder_that_wakes_answers_nothing_more() -> Result<(), String> {
    let root = Scratch::new();
    let r = root.path();
    let world = World::new();
    let da = FaultDisk::new(who_ns2(41), &world);
    let a = start(r, &da, 41)?;
    let na = open(&a.s, TABLE);
    check!(turn(&[&a], 10_000, || a.holds(na)), "A never holds the table");
    let word = hold_word(r, TABLE, 0, 1)?;
    let w = Writer::new(&a.host, TABLE, FIRST, 0);
    check!(turn(&[&a], 10_000, || w.count() >= 10), "A answers {} of 10 writes", w.count());
    let flush = da.pause(&[Op::SyncData], &format!("{word}-*"));
    check!(turn(&[&a], 2_000, || flush.try_arrived()), "A's journal never came to a flush");
    da.touches(false);
    let before = answered_by_now(&a, &w);
    let b = start(r, &FaultDisk::new(who(42), &world), 42)?;
    let nb = open(&b.s, TABLE);
    check!(turn(&[&a, &b], 5_000, || b.holds(nb)), "B never takes the table from A, hung past its lease");
    flush.go();
    let _ = turn(&[&a, &b], 1_000, || false);
    let answered = w.end();
    check!(answered.len() == before, "A, woken, answered {} writes after B took its table", answered.len() - before);
    check!(!leads(&a.s), "A, beaten, leads on");
    check!(b.stop(), "B's stop is not clean");
    drop(a);
    kept(r, TABLE, &[(FIRST, answered)])
}

/// DISK 2.5: A, hung past its lease with nobody writing to it, is beaten
/// by B. No flush of A's looks at its hold, so its touches do, and it
/// leads no more.
fn a_beaten_holder_at_rest_loses_its_table() -> Result<(), String> {
    let root = Scratch::new();
    let r = root.path();
    let world = World::new();
    let da = FaultDisk::new(who_ns2(41), &world);
    let a = start(r, &da, 41)?;
    let na = open(&a.s, TABLE);
    check!(turn(&[&a], 10_000, || a.holds(na)), "A never holds the table");
    let w = Writer::new(&a.host, TABLE, FIRST, 0);
    check!(turn(&[&a], 10_000, || w.count() >= 5), "A answers {} of 5 writes", w.count());
    let answered = w.end();
    da.touches(false);
    let b = start(r, &FaultDisk::new(who(42), &world), 42)?;
    let nb = open(&b.s, TABLE);
    check!(turn(&[&a, &b], 5_000, || b.holds(nb)), "B never takes the table from A, hung past its lease");
    check!(turn(&[&a, &b], 2_000, || !leads(&a.s)), "A, beaten with nobody writing to it, leads on");
    check!(a.stopped().is_empty(), "A stopped whole for one table: {:?}", a.stopped());
    check!(b.stop(), "B's stop is not clean");
    drop(a);
    kept(r, TABLE, &[(FIRST, answered)])
}

/// DISK 2.12: a second place of A's `hosts` list on A's root, which would
/// give one peer id two places, is refused while A lives, naming both and
/// the root. A goes on; once it is killed the root may move to the other.
fn two_places_of_one_hosts_list_on_one_root_are_refused_by_name() -> Result<(), String> {
    let root = Scratch::new();
    let r = root.path();
    let world = World::new();
    let hosts = ports(2);
    let at = |me: usize, pid: u32| {
        let what = (DIALS, journal::Dials::SHELL, Threads::One);
        start_at(r, &FaultDisk::new(who(pid), &world), pid, (&hosts, me), what, thread::current())
    };
    let a = at(0, 41)?;
    let refused = at(1, 42).err().ok_or("a second place of one hosts list is let in on one root")?;
    let named = ["config", &hosts[0], &hosts[1], &r.display().to_string()].iter().all(|w| refused.contains(*w));
    check!(named, "the refusal does not name both places and the root: {refused}");
    check!(a.stopped().is_empty() && records(r).len() == 1, "{:?} stopped, or records {:?}", a.stopped(), records(r));
    a.die(&world);
    let b = at(1, 43)?;
    check!(b.stop(), "the root at its other place: its stop is not clean");
    Ok(())
}

/// DISK 2.6, gone: `data/` deleted under a live server. Its log has no
/// name, so it stops whole and answers nothing after.
fn data_deleted_under_a_live_server_stops_it() -> Result<(), String> {
    gone(|r| rm_all(&r.join("data")))
}

/// The same with `data/` moved aside: the server's files keep their
/// names, but under another folder.
fn data_moved_aside_under_a_live_server_stops_it() -> Result<(), String> {
    gone(|r| fs::rename(r.join("data"), r.join("data-aside")))
}

/// The folder at `path` deleted whole: again while a server that takes the
/// table anew puts a folder back under the delete.
fn rm_all(path: &Path) -> io::Result<()> {
    let end = Instant::now() + Duration::from_secs(2);
    loop {
        match fs::remove_dir_all(path) {
            Err(e) if e.kind() == io::ErrorKind::DirectoryNotEmpty && Instant::now() < end => {}
            r => return r,
        }
    }
}

fn gone(how: fn(&Path) -> io::Result<()>) -> Result<(), String> {
    let root = Scratch::new();
    let r = root.path();
    let world = World::new();
    let a = start(r, &FaultDisk::new(who(41), &world), 41)?;
    let na = open(&a.s, TABLE);
    check!(turn(&[&a], 10_000, || a.holds(na)), "the server never holds the table");
    hold_word(r, TABLE, 0, 1)?;
    let w = Writer::new(&a.host, TABLE, FIRST, 0);
    check!(turn(&[&a], 10_000, || w.count() >= 10), "the server answers {} of 10 writes", w.count());
    how(r).map_err(|e| format!("data/ under a live server: {e}"))?;
    let late = Writer::new(&a.host, TABLE, 0x9b, 0);
    let stopped = turn(&[&a], 3_000, || !a.stopped().is_empty());
    let (late, _) = (late.end(), w.end());
    check!(stopped, "the server with data/ gone runs on");
    check!(late.is_empty(), "the server answered {} writes sent after data/ went", late.len());
    Ok(())
}

/// DISK 2.5 (`wipe.py`): `rm -rf data/` one file at a time under two
/// servers, the log's files first. B asks for A's table as the delete
/// runs, so it may make the table's folder anew with a log that has no
/// name: no server answers from a log that lost its name.
fn rm_rf_data_log_first_under_two_servers_leaves_no_answer() -> Result<(), String> {
    rm_rf(false)
}

/// The same with the tables' folders deleted before the log.
fn rm_rf_data_tables_first_under_two_servers_leaves_no_answer() -> Result<(), String> {
    rm_rf(true)
}

/// Each file and folder under `dir`, children before their folder, the
/// names of one folder in order or reversed.
fn walk_down(dir: &Path, reversed: bool, out: &mut Vec<PathBuf>) {
    let mut names: Vec<PathBuf> = fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect();
    names.sort();
    if reversed {
        names.reverse();
    }
    for p in names {
        if p.is_dir() {
            walk_down(&p, reversed, out);
        }
        out.push(p);
    }
}

fn rm_rf(tables_first: bool) -> Result<(), String> {
    let root = Scratch::new();
    let r = root.path();
    let world = World::new();
    let da = FaultDisk::new(who(41), &world);
    let a = start(r, &da, 41)?;
    let na = open(&a.s, TABLE);
    check!(turn(&[&a], 10_000, || a.holds(na)), "A never holds orders");
    let b = start(r, &FaultDisk::after(&da, who(42)), 42)?;
    let nb = open(&b.s, OTHER);
    check!(turn(&[&a, &b], 10_000, || b.s.is_open(nb)), "B never holds stock beside A");
    let (wa, wb) = (Writer::new(&a.host, TABLE, FIRST, 0), Writer::new(&b.host, OTHER, 0xb1, 0));
    check!(turn(&[&a, &b], 10_000, || wa.count() >= 5 && wb.count() >= 5), "the two servers answer writes");
    let _ = open(&b.s, TABLE);
    // "#log" sorts before "orders" and "stock": in order, the log goes first.
    let mut files = Vec::new();
    walk_down(&r.join("data"), tables_first, &mut files);
    for f in files.iter().chain(std::iter::once(&r.join("data"))) {
        let _ = if f.is_dir() { fs::remove_dir(f) } else { fs::remove_file(f) };
        let _ = turn(&[&a, &b], 20, || false);
    }
    let _ = rm_all(&r.join("data"));
    let (la, lb) = (Writer::new(&a.host, TABLE, 0x9a, 0), Writer::new(&b.host, OTHER, 0x9b, 0));
    let both = turn(&[&a, &b], 3_000, || !a.stopped().is_empty() && !b.stopped().is_empty());
    let late = la.end().len() + lb.end().len();
    let _ = (wa.end(), wb.end());
    check!(both, "a server whose log lost its name runs on: A {:?}, B {:?}", a.stopped(), b.stopped());
    check!(late == 0, "{late} writes answered after data/ was deleted");
    Ok(())
}

/// DISK 2.3 and 2.6: one table's folder deleted. The log keeps its name, so
/// only that table is lost: the server does not stop, and the other table
/// answers on. The lost one is refused when it asks again, broken, with
/// nothing made at its path, by this start and by the next; the folder put
/// back, the start after answers with every write answered before.
fn one_table_s_folder_deleted_loses_that_table_alone() -> Result<(), String> {
    let root = Scratch::new();
    let r = root.path();
    let world = World::new();
    let a = start(r, &FaultDisk::new(who(41), &world), 41)?;
    let (no, ns) = (open(&a.s, TABLE), open(&a.s, OTHER));
    check!(turn(&[&a], 10_000, || a.s.is_open(no) && a.s.is_open(ns)), "the server never holds both tables");
    hold_word(r, TABLE, 0, 1)?;
    hold_word(r, OTHER, 0, 1)?;
    let (ws, wo) = (Writer::new(&a.host, OTHER, 0x51, 0), Writer::new(&a.host, TABLE, FIRST, 0));
    let both = || ws.count() >= 5 && wo.count() >= 5;
    check!(turn(&[&a], 10_000, both), "{} and {} of 5 writes answered", ws.count(), wo.count());
    let first = wo.end();
    let (folder, aside) = (r.join("data").join(TABLE), r.join("aside"));
    fs::rename(&folder, &aside).map_err(|e| format!("orders' folder: {e}"))?;
    let lo = Writer::new(&a.host, TABLE, 0x52, 0);
    let before = ws.count();
    let on = turn(&[&a], 3_000, || ws.count() >= before + 10);
    let _ = (lo.end(), ws.end());
    check!(a.stopped().is_empty(), "the server stopped whole for one table's folder: {:?}", a.stopped());
    check!(on, "stock stopped answering when orders' folder went");
    check!(turn(&[&a], 5_000, || a.s.why(TABLE).is_some()), "the table is not said to be broken");
    broken(&a, "journal-unreadable")?;
    check!(a.stop(), "the server's stop is not clean");
    let b = start(r, &FaultDisk::new(who(42), &world), 42)?;
    let nb = open(&b.s, TABLE);
    check!(!turn(&[&b], 1_000, || b.s.is_open(nb)), "the next start opens a table whose folder was deleted");
    broken(&b, "journal-unreadable")?;
    check!(!folder.exists(), "a refused take made the folder again");
    check!(b.stop(), "the next start's stop is not clean");
    fs::rename(&aside, &folder).map_err(|e| format!("orders' folder put back: {e}"))?;
    let c = start(r, &FaultDisk::new(who(43), &world), 43)?;
    let nc = open(&c.s, TABLE);
    check!(turn(&[&c], 10_000, || c.holds(nc)), "the folder put back, the table is not held: {:?}", c.stopped());
    check!(c.stop(), "the last start's stop is not clean");
    kept(r, TABLE, &[(FIRST, first)])
}

/// DISK 2.5 (`look.py`): A holds at 1 with an answer waiting on a held
/// flush; holds 2 and 3 are made above it, and the old ones go lowest
/// first, as C at 3 deletes them. In each order of A's two `stat`s of its
/// look and the two deletes, A gives way and answers nothing.
fn each_order_of_the_look_and_the_deletes_gives_way() -> Result<(), String> {
    // L: A's next stat runs; D: the next delete, lowest first.
    for order in ["LLDD", "LDLD", "LDDL", "DLLD", "DLDL", "DDLL"] {
        one_order(order).map_err(|e| format!("{order}: {e}"))?;
    }
    Ok(())
}

fn one_order(order: &str) -> Result<(), String> {
    let root = Scratch::new();
    let r = root.path();
    let world = World::new();
    let d = FaultDisk::new(who(41), &world);
    let a = start(r, &d, 41)?;
    let na = open(&a.s, TABLE);
    check!(turn(&[&a], 10_000, || a.holds(na)), "A never holds the table");
    let word = hold_word(r, TABLE, 0, 1)?;
    let w = Writer::new(&a.host, TABLE, FIRST, 0);
    check!(turn(&[&a], 10_000, || w.count() >= 5), "A answers {} of 5 writes", w.count());
    // The lease's thread looks at the holds too, after each of its touches
    // (`dir-lease.8/rest`). It is held in one, so each stat below is the
    // journal's.
    let touch = d.pause(&[Op::ReadSmall], &word);
    check!(turn(&[&a], 2_000, || touch.try_arrived()), "A's lease thread never came to a touch");
    let flush = d.pause(&[Op::SyncData], &format!("{word}-*"));
    check!(turn(&[&a], 2_000, || flush.try_arrived()), "A's journal never came to a flush");
    let before = answered_by_now(&a, &w);
    plant_hold(r, TABLE, 0, 2, NOBODY)?;
    plant_hold(r, TABLE, 0, 3, NOBODY)?;
    // A's own take of the table above them is held up to the row's end.
    let _again = d.pause(&[Op::HardLink], "hold-4");
    let mut look: Option<Pause> = Some(d.pause(&[Op::FileIdOf], "hold-*"));
    flush.go();
    if !look.as_ref().is_some_and(|p| turn(&[&a], 2_000, || p.try_arrived())) {
        return Err("A's look never came to a stat of its holds".into());
    }
    let mut deleted = 0;
    for step in order.chars() {
        if step == 'D' {
            deleted += 1;
            let file = group(r, TABLE, 0).join(format!("hold-{deleted}"));
            fs::remove_file(&file).map_err(|e| format!("{}: {e}", rel(r, &file)))?;
            continue;
        }
        // A's stat runs: the next one waits, or A gave way after this one.
        let Some(p) = look.take() else { continue };
        let next = d.pause(&[Op::FileIdOf], "hold-*");
        p.go();
        if turn(&[&a], 1_000, || next.try_arrived() || !leads(&a.s)) && leads(&a.s) {
            look = Some(next);
        }
    }
    drop(look);
    let _ = turn(&[&a], 1_000, || false);
    let after = w.end();
    check!(after.len() == before, "A answered {} writes with holds made above its own", after.len() - before);
    check!(!leads(&a.s), "A, beaten, leads on");
    Ok(())
}

/// DISK 2.9: the store thread's look before its create fails, a hold of a
/// start that is gone made above. That is one table lost, not the server:
/// the table is taken again above it, and its open goes on.
fn a_create_whose_look_fails_takes_the_table_again() -> Result<(), String> {
    let root = Scratch::new();
    let r = root.path();
    let d = FaultDisk::new(who(41), &World::new());
    let a = start(r, &d, 41)?;
    // Each group's `start` is written by the take, then again with the
    // candidate; the next look at a hold is the create's.
    let mut write = d.pause(&[Op::Rename], "start-*.new");
    let na = open(&a.s, TABLE);
    for k in 1..=4 {
        check!(turn(&[&a], 5_000, || write.try_arrived()), "the start files are written {} times, not 4", k - 1);
        let next = if k < 4 { d.pause(&[Op::Rename], "start-*.new") } else { d.pause(&[Op::FileIdOf], "hold-*") };
        std::mem::replace(&mut write, next).go();
    }
    check!(turn(&[&a], 5_000, || write.try_arrived()), "the create's look never came to a stat");
    plant_hold(r, TABLE, 0, 2, NOBODY)?;
    write.go();
    check!(turn(&[&a], 5_000, || a.holds(na)), "the open never ends: {:?}", a.stopped());
    check!(top(r, TABLE, 0) == Some(3), "group 0's highest hold is {:?}, not 3", top(r, TABLE, 0));
    check!(a.stop(), "the server's stop is not clean");
    Ok(())
}

/// DISK 2.7 and 2.8: group 1 idle beside a busy group 0. Saves and the
/// delete rule keep the log bounded: the idle group's `start` names no
/// old segment for ever.
fn an_idle_group_beside_a_busy_one_keeps_the_log_bounded() -> Result<(), String> {
    let root = Scratch::new();
    let r = root.path();
    let world = World::new();
    let tiny = journal::Dials { segment: 4 << 20, margin: (1 << 20) + 4096, cap: 1 << 20, ..journal::Dials::SHELL };
    let a = start_on(r, &FaultDisk::new(who(41), &world), 41, (tiny, Threads::One), thread::current())?;
    let na = open(&a.s, TABLE);
    check!(turn(&[&a], 10_000, || a.holds(na)), "the server never holds the table");
    let word = hold_word(r, TABLE, 0, 1)?;
    // Writes of 4 KiB, all in group 0's half: about 24 MiB, six segments.
    let w = Writer::new(&a.host, TABLE, FIRST, 4096);
    check!(turn(&[&a], 120_000, || w.count() >= 6_000), "the server answers {} of 6,000 writes", w.count());
    let _ = w.end();
    let kept = segments(r, &word).len();
    check!(kept <= 3, "{kept} segments kept with group 1 idle, its start holding the oldest");
    check!(a.stop(), "the server's stop is not clean");
    Ok(())
}

/// DISK 2.3, a missing file found once: B, judged by its touch, hangs as
/// it opens `start-1`; C takes the table and `start-1` goes, as C's tidy
/// may delete it. B finds it missing, looks at its hold, finds `hold-3`
/// above it and gives way, not `broken`.
fn a_missing_file_found_once_gives_way() -> Result<(), String> {
    let world = World::new();
    let (root, first) = a_dead_holder(&world, 41, 10)?;
    let r = root.path();
    let db = FaultDisk::new(who_ns2(42), &world);
    let read = db.pause(&[Op::OpenRead], "start-1-*");
    let b = start_off(r, &db, 42);
    check!(read.arrived(), "B never came to read start-1");
    db.touches(false);
    let c = start(r, &FaultDisk::new(who(43), &world), 43)?;
    let nc = open(&c.s, TABLE);
    check!(turn(&[&c], 5_000, || c.holds(nc)), "C never takes the table from B, hung past its lease");
    for g in 0..2 {
        for e in fs::read_dir(group(r, TABLE, g)).into_iter().flatten().flatten() {
            if e.file_name().to_string_lossy().starts_with("start-1-") {
                let _ = fs::remove_file(e.path());
            }
        }
    }
    let w = Writer::new(&c.host, TABLE, 0xc3, 0);
    read.go();
    let (b, nb) = joined(b)?;
    check!(!turn(&[&b, &c], 1_000, || b.s.is_open(nb)), "B, its start-1 gone and hold-3 above it, holds the table");
    check!(
        !b.stopped().iter().any(|h| h.contains("broken")),
        "B stopped the table broken while C holds it: {:?}",
        b.stopped()
    );
    check!(turn(&[&b, &c], 5_000, || w.count() >= 10), "C answers {} of 10 writes", w.count());
    let answered = w.end();
    check!(c.stop(), "C's stop is not clean");
    drop(b);
    kept(r, TABLE, &[(FIRST, first), (0xc3, answered)])
}

/// DISK 2.3, a missing file found twice: A held the table and died, B
/// took it and died, and A's log files, which B's `start` names, are
/// deleted by hand. C finds one missing, looks at its hold, reads the
/// newest `start` again, finds it still named: the table is broken and
/// stops alone. C goes on, answers another table's writes, and says why.
fn a_missing_file_found_twice_stops_the_table_broken() -> Result<(), String> {
    let world = World::new();
    let (root, _) = a_dead_holder(&world, 41, 10)?;
    let r = root.path();
    let wa = hold_word(r, TABLE, 0, 1)?;
    let b = start(r, &FaultDisk::new(who(42), &world), 42)?;
    let nb = open(&b.s, TABLE);
    check!(turn(&[&b], 5_000, || b.holds(nb)), "B never takes the dead holder's table");
    let w = Writer::new(&b.host, TABLE, 0xb2, 0);
    check!(turn(&[&b], 10_000, || w.count() >= 10), "B answers {} of 10 writes", w.count());
    let _ = w.end();
    b.die(&world);
    let gone = segments(r, &wa);
    check!(!gone.is_empty(), "A's log has no segment named {wa}-<chain>");
    for s in &gone {
        fs::remove_file(s).map_err(|e| format!("{}: {e}", rel(r, s)))?;
    }
    let c = start(r, &FaultDisk::new(who(43), &world), 43)?;
    let nc = open(&c.s, TABLE);
    check!(!turn(&[&c], 3_000, || c.s.is_open(nc)), "C holds a table whose start names log files that are gone");
    broken(&c, "journal-unreadable")?;
    let no = open(&c.s, OTHER);
    check!(turn(&[&c], 10_000, || c.holds(no)), "the other table is never held");
    let w = Writer::new(&c.host, OTHER, 0xc3, 0);
    check!(turn(&[&c], 10_000, || w.count() >= 10), "the other table answers {} of 10 writes", w.count());
    let _ = w.end();
    broken(&c, "journal-unreadable")
}

/// `up` runs on, and says that the table is broken by the refusal `name`.
fn broken(up: &Up, name: &str) -> Result<(), String> {
    let (why, stopped) = (up.s.why(TABLE).unwrap_or_default(), up.stopped());
    check!(stopped.is_empty(), "the server stopped: {stopped:?}");
    check!(why.starts_with(&format!("broken\n{name}\n")), "the table is not broken by {name}: {why:?}");
    Ok(())
}
