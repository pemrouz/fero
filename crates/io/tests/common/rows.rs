//! The rows of the root table (spec/SHELL.md 5.3; spec/DISK.md 2.1, 2.2):
//! a start's open (the project, the root's id, the start's record, its
//! names and rolls), the judge of another start's record (`dir-lease.3` to
//! `.6`), which a take asks of a hold's start, and the lease thread that
//! touches the record (`.7`, `.8`). Each row is a root on a real temporary
//! folder, and one or more processes, each a `FaultDisk` with its own
//! planted identity.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use ::io::disk::{Disk, Hooked, RealDisk};
use ::io::lease::{judge_start, Judged, Me};

use super::fault::{FaultDisk, Keep, Op, Who, World};
use super::*;
use crate::check;

/// Every row, by name.
pub const ROWS: &[(&str, Row)] = &[
    ("an_empty_root_makes_its_id_and_record", an_empty_root_makes_its_id_and_record),
    ("a_root_of_another_project_is_refused_naming_both", a_root_of_another_project_is_refused_naming_both),
    ("a_root_of_another_project_is_left_as_it_was", a_root_of_another_project_is_left_as_it_was),
    ("a_root_at_another_address_is_the_same_root", a_root_at_another_address_is_the_same_root),
    ("a_first_open_writes_the_project", a_first_open_writes_the_project),
    ("bad_dials_are_refused_before_the_disk", bad_dials_are_refused_before_the_disk),
    ("a_record_reads_whole_after_a_power_cut", a_record_reads_whole_after_a_power_cut),
    ("two_starts_open_one_root_each_with_its_record", two_starts_open_one_root_each_with_its_record),
    ("live_pid_in_this_namespace_is_live", live_pid_in_this_namespace_is_live),
    ("foreign_machine_is_live_however_old", foreign_machine_is_live_however_old),
    ("unknown_machine_after_another_boot_is_foreign", unknown_machine_after_another_boot_is_foreign),
    ("two_machines_with_no_id_are_never_one", two_machines_with_no_id_are_never_one),
    ("this_machine_after_a_reboot_is_judged_by_lease", this_machine_after_a_reboot_is_judged_by_lease),
    ("dead_pid_is_gone_at_once", dead_pid_is_gone_at_once),
    ("pid_reused_is_gone", pid_reused_is_gone),
    ("zombie_is_gone", zombie_is_gone),
    ("dead_state_is_gone", dead_state_is_gone),
    ("pid_ending_during_the_read_is_dead", pid_ending_during_the_read_is_dead),
    ("dead_by_pid_but_touched_is_gone", dead_by_pid_but_touched_is_gone),
    ("other_namespace_touching_holder_is_live", other_namespace_touching_holder_is_live),
    ("other_namespace_quiet_lease_is_gone_whatever_its_pid", other_namespace_quiet_lease_is_gone_whatever_its_pid),
    ("forward_clock_step_still_watches_a_lease_holder", forward_clock_step_still_watches_a_lease_holder),
    ("a_record_that_does_not_read_is_gone", a_record_that_does_not_read_is_gone),
    ("release_removes_its_own_record", release_removes_its_own_record),
    ("release_leaves_a_record_not_its_own", release_leaves_a_record_not_its_own),
    ("lease_thread_keeps_touching", lease_thread_keeps_touching),
    ("lease_thread_stops_on_a_foreign_record", lease_thread_stops_on_a_foreign_record),
    ("lease_thread_stops_when_the_record_is_gone", lease_thread_stops_when_the_record_is_gone),
    ("a_failed_open_leaves_no_record", a_failed_open_leaves_no_record),
    ("only_own_word_names_are_made", only_own_word_names_are_made),
    ("a_root_of_the_older_tree_is_refused_and_left_as_it_was", a_root_of_the_older_tree_is_refused_and_left_as_it_was),
    ("the_record_is_whole_and_flushed_before_any_other_file", the_record_is_whole_and_flushed_before_any_other_file),
    ("two_starts_at_once_agree_on_the_root_s_id", two_starts_at_once_agree_on_the_root_s_id),
    ("an_id_file_of_another_length_is_refused", an_id_file_of_another_length_is_refused),
    ("a_root_whose_id_file_is_gone_is_refused", a_root_whose_id_file_is_gone_is_refused),
    ("a_start_that_another_overtakes_at_its_id_takes_that_id", a_start_that_another_overtakes_at_its_id_takes_that_id),
    ("a_network_file_system_is_refused_before_the_record", a_network_file_system_is_refused_before_the_record),
    ("a_file_system_with_no_hard_links_is_refused_by_name", a_file_system_with_no_hard_links_is_refused_by_name),
    ("roll_leaves_a_reader_whole", roll_leaves_a_reader_whole),
    ("roll_survives_a_power_cut", roll_survives_a_power_cut),
];

const ME: u32 = 4101;
const OTHER: u32 = 4102;
const M3: [u8; 16] = [3; 16];

/// The record `data/#log/<word>` of this start, as it reads now.
fn record_of(dir: &Scratch, o: &Life) -> String {
    fs::read_to_string(record_path(dir, o)).unwrap_or_default()
}

/// The path of this start's record.
fn record_path(dir: &Scratch, o: &Life) -> PathBuf {
    log_of(dir.path()).join(format!("{:016x}", o.word()))
}

/// The records in `data/#log/`: each name of 16 hex digits alone.
fn records(dir: &Scratch) -> Vec<String> {
    let mut out: Vec<String> = fs::read_dir(log_of(dir.path()))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n.len() == 16 && n.bytes().all(|b| b.is_ascii_hexdigit()))
        .collect();
    out.sort();
    out
}

/// The earlier start of the rows' judges: word 3.
const W3: u64 = word(3);

/// The record of start `W3`, of process `w`, touched `ago` before now:
/// its path.
fn record_w3(dir: &Scratch, w: &Who, ago: Duration) -> PathBuf {
    let log = log_of(dir.path());
    fs::create_dir_all(&log).unwrap();
    let path = log.join(format!("{W3:016x}"));
    fs::write(&path, start_line(w, 0)).unwrap();
    touch_ago(&path, ago);
    path
}

/// How process `a` judges the start whose record is `path` (DISK 2.2).
fn judged(a: &Arc<FaultDisk>, path: &Path) -> Result<Judged, String> {
    let me = Me::read(&**a).map_err(|e| format!("me: {e}"))?;
    judge_start(&**a, &me, DIALS, path).map_err(|e| format!("the judge: {e}"))
}

/// How process `by` of `w` judges a record of `holder`, touched `ago`
/// before now.
fn judge_of(w: &Arc<World>, by: Who, holder: &Who, ago: Duration) -> Result<Judged, String> {
    let dir = Scratch::new();
    let path = record_w3(&dir, holder, ago);
    judged(&process(w, by), &path)
}

/// Live at the rows' address.
fn live() -> Judged {
    Judged::Live(ADDRESS.into())
}

// ---- the open ----

/// An empty root: `data/#id` holds the root's 16 bytes, `data/#log/<word>`
/// the start's record line with its address, and the start has its
/// recording folder under `runs/`.
fn an_empty_root_makes_its_id_and_record() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    let a = process(&w, who(ME));
    let o = open(&a, &dir).map_err(|e| format!("not opened: {e}"))?;
    let id = fs::read(dir.join("data").join("#id")).unwrap_or_default();
    check!(id == o.member() && o.member() != [0; 16], "data/#id holds {id:?}");
    let want = o.lease().record_line();
    check!(record_of(&dir, &o) == want, "the record holds {:?}", record_of(&dir, &o));
    check!(want.ends_with(&format!(" address={ADDRESS}\n")), "the record names no address: {want:?}");
    check!(record_of(&dir, &o).starts_with("fero-lock 1 pid=4101 "), "the record names {:?}", record_of(&dir, &o));
    check!(o.runs().parent() == Some(dir.join("runs").as_path()), "its recording is at {:?}", o.runs());
    check!(o.runs().is_dir(), "no recording folder");
    Ok(())
}

/// DISK 2.2: the power goes just after the record is renamed onto its
/// name and the folder flushed. Its bytes were flushed before the rename,
/// so the record reads whole, and a judge finds its pid dead.
fn a_record_reads_whole_after_a_power_cut() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    let a = process(&w, who(ME));
    a.cut_after(Op::SyncDir, "#log", Keep::Nothing);
    let r = open(&a, &dir);
    check!(r.is_err(), "the open ran past the cut");
    let names = records(&dir);
    let [name] = &names[..] else { return Err(format!("records: {names:?}")) };
    let path = log_of(dir.path()).join(name);
    let line = fs::read_to_string(&path).unwrap_or_default();
    check!(line.starts_with("fero-lock 1 pid=4101 ") && line.ends_with('\n'), "the record holds {line:?}");
    w.kill(ME);
    let b = process(&w, who(OTHER));
    check!(judged(&b, &path)? == Judged::Gone, "its start is not judged gone");
    Ok(())
}

/// DISK 2.10: there is no lock on a root. Two starts open it at once,
/// each with its own word and record; neither is refused.
fn two_starts_open_one_root_each_with_its_record() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    let (a, b) = (process(&w, who(ME)), process(&w, who(OTHER)));
    let oa = open(&a, &dir).map_err(|e| format!("the first: {e}"))?;
    let ob = open(&b, &dir).map_err(|e| format!("the second: {e}"))?;
    check!(oa.word() != ob.word() && oa.member() == ob.member(), "two words, one root's id");
    check!(records(&dir).len() == 2, "records: {:?}", records(&dir));
    Ok(())
}

// ---- the judge: live ----

/// `.4`: a start in this namespace whose pid runs with its start time is
/// live, however old its touch.
fn live_pid_in_this_namespace_is_live() -> Result<(), String> {
    let w = World::new();
    let _holder = process(&w, who(OTHER));
    check!(judge_of(&w, who(ME), &who(OTHER), OLD)? == live(), "not live");
    Ok(())
}

// ---- another machine ----

/// `.3`: a start on another machine is never gone, however old.
fn foreign_machine_is_live_however_old() -> Result<(), String> {
    let w = World::new();
    let far = Who { boot: "boot-b".into(), host: Some("host-b".into()), ..who(4100) };
    check!(judge_of(&w, who(ME), &far, OLD)? == live(), "not live");
    Ok(())
}

/// A record of another boot from a machine with no machine id cannot be
/// told from another machine's: never gone.
fn unknown_machine_after_another_boot_is_foreign() -> Result<(), String> {
    let w = World::new();
    let far = Who { boot: "boot-b".into(), host: None, ..who(4100) };
    check!(judge_of(&w, who(ME), &far, OLD)? == live(), "not live");
    Ok(())
}

/// `.3`: two machines that both have no machine id (`-`) are never taken
/// for one: a record of another boot from such a machine is live.
fn two_machines_with_no_id_are_never_one() -> Result<(), String> {
    let w = World::new();
    let far = Who { boot: "boot-b".into(), host: None, ..who(4100) };
    check!(judge_of(&w, Who { host: None, ..who(ME) }, &far, OLD)? == live(), "not live");
    Ok(())
}

/// A record of this machine's earlier boot is judged by its lease: an
/// hour untouched, it is gone.
fn this_machine_after_a_reboot_is_judged_by_lease() -> Result<(), String> {
    let w = World::new();
    let before = Who { boot: "boot-0".into(), ..who(ME) };
    check!(judge_of(&w, who(ME), &before, OLD)? == Judged::Gone, "not gone");
    Ok(())
}

// ---- gone by pid ----

/// `.4`: a start of this namespace whose pid is gone, touched just now, is
/// gone at once, with no watch for the rest of its lease: under the
/// shell's dials, well within a quarter of a touch (1 s).
fn dead_pid_is_gone_at_once() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    let path = record_w3(&dir, &who(OTHER), NOW);
    let a = process(&w, who(ME));
    let me = Me::read(&*a).map_err(|e| format!("me: {e}"))?;
    let t0 = Instant::now();
    let j = judge_start(&*a, &me, Dials::SHELL, &path).map_err(|e| format!("the judge: {e}"))?;
    let took = t0.elapsed();
    check!(j == Judged::Gone, "judged {j:?}");
    check!(took < Duration::from_nanos(Dials::SHELL.touch_ns / 4), "judged after {took:?}");
    Ok(())
}

/// `.4`: a pid that runs with another start time is another process: the
/// start is gone, judged by its pid alone, though touched just now.
fn pid_reused_is_gone() -> Result<(), String> {
    let w = World::new();
    w.run(OTHER, 99_999);
    check!(judge_of(&w, who(ME), &who(OTHER), NOW)? == Judged::Gone, "not gone");
    Ok(())
}

/// `.4`: a zombie, ended and not reaped, does not live.
fn zombie_is_gone() -> Result<(), String> {
    let w = World::new();
    w.zombie(OTHER, who(OTHER).start);
    check!(judge_of(&w, who(ME), &who(OTHER), OLD)? == Judged::Gone, "not gone");
    Ok(())
}

/// `.4`: a process in state `X`, dead and about to go, does not live.
fn dead_state_is_gone() -> Result<(), String> {
    let w = World::new();
    w.dead(OTHER, who(OTHER).start);
    check!(judge_of(&w, who(ME), &who(OTHER), OLD)? == Judged::Gone, "not gone");
    Ok(())
}

/// `.4`: a start that ends while its `/proc` entry is read fails the read
/// with "no such process": it is dead, not a disk error.
fn pid_ending_during_the_read_is_dead() -> Result<(), String> {
    let w = World::new();
    w.ending(OTHER);
    check!(judge_of(&w, who(ME), &who(OTHER), OLD)? == Judged::Gone, "not gone");
    Ok(())
}

/// `.4`: a start judged dead by its pid is not watched, so a touch of its
/// record after the judge began saves it no more than its pid does.
fn dead_by_pid_but_touched_is_gone() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    let path = record_w3(&dir, &who(OTHER), NOW);
    let p = path.clone();
    let toucher = thread::spawn(move || {
        thread::sleep(Duration::from_millis(40));
        touch_ago(&p, Duration::ZERO);
    });
    let a = process(&w, who(ME));
    let j = judged(&a, &path);
    let _ = toucher.join();
    check!(j? == Judged::Gone, "not gone");
    Ok(())
}

// ---- gone by lease ----

/// `.6`: a start in another namespace that goes on touching is live: the
/// watch sees its touch.
fn other_namespace_touching_holder_is_live() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    let b = process(&w, who_ns2(4103));
    let (held, lost) = open_with(&b, &dir).map_err(|e| format!("the holder: {e}"))?;
    let a = process(&w, who(ME));
    check!(judged(&a, &record_path(&dir, &held))? == live(), "not live");
    check!(lost_of(&lost).is_none(), "the holder lost its record");
    Ok(())
}

/// `.5`: a start in another namespace untouched for a whole lease is
/// gone, even when a process here has its pid and start time.
fn other_namespace_quiet_lease_is_gone_whatever_its_pid() -> Result<(), String> {
    let w = World::new();
    let there = who_ns2(4103);
    w.run(there.pid, there.start);
    check!(judge_of(&w, who(ME), &there, OLD)? == Judged::Gone, "not gone");
    Ok(())
}

/// Gap 5: after a forward step of the wall clock every touch looks a lease
/// old. A start in another namespace that goes on touching is still
/// watched for two touches and a poll, and seen: it is live.
fn forward_clock_step_still_watches_a_lease_holder() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    let b = process(&w, who_ns2(4103));
    b.touches_behind(OLD);
    let (held, lost) = open_with(&b, &dir).map_err(|e| format!("the holder: {e}"))?;
    let record = record_path(&dir, &held);
    let until = Instant::now() + Duration::from_secs(2);
    while fs::metadata(&record).and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().unwrap_or_default() < LEASE_D) {
        check!(Instant::now() < until, "the holder never touched its record");
        thread::sleep(Duration::from_millis(1));
    }
    let a = process(&w, who(ME));
    check!(judged(&a, &record)? == live(), "not live");
    check!(lost_of(&lost).is_none(), "the holder lost its record");
    Ok(())
}

/// One lease, as a span.
const LEASE_D: Duration = Duration::from_nanos(LEASE);

/// DISK 2.2: a start whose record does not read is gone, as one with no
/// record: a record is written whole (a side name and a rename), so one
/// that does not read was never a running start's.
fn a_record_that_does_not_read_is_gone() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    let path = record_w3(&dir, &who(OTHER), OLD);
    fs::write(&path, "garbage\n").unwrap();
    let a = process(&w, who(ME));
    check!(judged(&a, &path)? == Judged::Gone, "not gone");
    fs::remove_file(&path).unwrap();
    check!(judged(&a, &path)? == Judged::Gone, "no record: not gone");
    Ok(())
}

// ---- the release and the lease thread ----

/// DISK 2.6: a clean stop deletes its own record.
fn release_removes_its_own_record() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    let a = process(&w, who(ME));
    let o = open(&a, &dir).map_err(|e| format!("not opened: {e}"))?;
    let path = record_path(&dir, &o);
    let gone = o.release().map_err(|e| format!("release: {e}"))?;
    check!(gone && !path.exists(), "the record is left");
    Ok(())
}

/// A release deletes only its own record: a file put over its name stays.
fn release_leaves_a_record_not_its_own() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    let a = process(&w, who(ME));
    let o = open(&a, &dir).map_err(|e| format!("not opened: {e}"))?;
    let path = record_path(&dir, &o);
    let other = start_line(&who(OTHER), 0);
    put_over(&path, &other);
    let gone = o.release().map_err(|e| format!("release: {e}"))?;
    check!(!gone && fs::read_to_string(&path).unwrap_or_default() == other, "the other's record went");
    Ok(())
}

/// Puts `line` over the file at `path`, by a side file and a rename.
fn put_over(path: &Path, line: &str) {
    let side = path.with_extension("side");
    fs::write(&side, line).unwrap();
    touch_ago(&side, OLD);
    fs::rename(&side, path).unwrap();
}

/// `.7`: the lease thread touches the record on its own.
fn lease_thread_keeps_touching() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    let a = process(&w, who(ME));
    let (o, lost) = open_with(&a, &dir).map_err(|e| format!("not opened: {e}"))?;
    let path = record_path(&dir, &o);
    touch_ago(&path, OLD);
    let before = touched(&path);
    thread::sleep(Duration::from_millis(100));
    check!(touched(&path) > before, "no touch in 100 ms");
    check!(lost_of(&lost).is_none(), "the record was lost");
    drop(o);
    Ok(())
}

/// `.8`: the lease thread touches only its own record; once its name holds
/// another file, the process is told it lost its record, and the other
/// file is not touched.
fn lease_thread_stops_on_a_foreign_record() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    let a = process(&w, who(ME));
    let (o, lost) = open_with(&a, &dir).map_err(|e| format!("not opened: {e}"))?;
    let path = record_path(&dir, &o);
    put_over(&path, &start_line(&who(OTHER), 0));
    let before = touched(&path);
    thread::sleep(Duration::from_millis(150));
    let r = lost_of(&lost);
    check!(r.as_ref().is_some_and(|r| r.name == "dir-held" && r.code == 122), "not told: {r:?}");
    check!(touched(&path) == before, "the other's file was touched");
    drop(o);
    Ok(())
}

/// `.8`: a record deleted by hand leaves the start no record of its own:
/// the process is told it lost it.
fn lease_thread_stops_when_the_record_is_gone() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    let a = process(&w, who(ME));
    let (o, lost) = open_with(&a, &dir).map_err(|e| format!("not opened: {e}"))?;
    fs::remove_file(record_path(&dir, &o)).unwrap();
    thread::sleep(Duration::from_millis(150));
    let r = lost_of(&lost);
    check!(r.as_ref().is_some_and(|r| r.name == "dir-held" && r.code == 122), "not told: {r:?}");
    drop(o);
    Ok(())
}

/// SHELL 2.4: an open that fails leaves no record behind. Each disk call
/// of an open of an empty root fails once in turn, with the process living
/// on: the failed open leaves no record, and the next open opens.
fn a_failed_open_leaves_no_record() -> Result<(), String> {
    let mut left = Vec::new();
    for n in 0.. {
        let dir = Scratch::new();
        let failed = Arc::new(Mutex::new(None));
        let (f2, opener, calls) = (Arc::clone(&failed), thread::current().id(), AtomicU64::new(0));
        let hook = move |op, path: &Path| {
            if thread::current().id() != opener || calls.fetch_add(1, Ordering::Relaxed) != n {
                return Ok(());
            }
            *f2.lock().unwrap() = Some(format!("{op:?} {}", path.display()));
            Err(std::io::Error::from_raw_os_error(nix::errno::Errno::EIO as i32))
        };
        let first = dir::open(Arc::new(Hooked { hook, free: None }), dir.path(), &opts(), super::hook().0);
        let Some(failed) = failed.lock().unwrap().take() else { break };
        if first.is_ok() {
            continue;
        }
        if !records(&dir).is_empty() {
            left.push(format!("call {n}, {failed}: {:?}", records(&dir)));
        }
        let next = dir::open(Arc::new(RealDisk), dir.path(), &opts(), super::hook().0);
        if let Err(e) = &next {
            left.push(format!("call {n}, {failed}: the next open: {e}"));
        }
    }
    check!(
        left.is_empty(),
        "{} failed calls leave a record or a root that does not open, the first: {}",
        left.len(),
        left[0]
    );
    Ok(())
}

/// Dials that do not hold together are refused as bad input before any
/// disk call: a lease of less than 3 touches, a poll longer than a touch, a
/// dial of 0.
fn bad_dials_are_refused_before_the_disk() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    let a = process(&w, who(ME));
    let d: Arc<dyn Disk> = Arc::clone(&a) as Arc<dyn Disk>;
    let calls = a.log().len();
    let bent = [
        Dials { lease_ns: 2 * DIALS.touch_ns, ..DIALS },
        Dials { poll_ns: DIALS.touch_ns + 1, ..DIALS },
        Dials { poll_ns: 0, ..DIALS },
        Dials { lease_ns: 0, touch_ns: 0, poll_ns: 0 },
    ];
    for dials in bent {
        let r = dir::open(Arc::clone(&d), dir.path(), &Opts { dials, ..opts() }, hook().0);
        check!(
            matches!(&r, Err(Error::Disk(e)) if e.kind() == std::io::ErrorKind::InvalidInput),
            "{dials:?}: {}",
            shown(&r)
        );
        check!(a.log().len() == calls, "{dials:?}: the disk was touched: {:?}", &a.log()[calls..]);
    }
    check!(!dir.join("data").exists(), "data/ was made");
    Ok(())
}

/// `dir-lease.19`: a root whose `project` names another project is refused
/// at its open, naming both, before it makes anything of its own.
fn a_root_of_another_project_is_refused_naming_both() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    fs::write(dir.join("project"), "6661726d\n").unwrap();
    let a = process(&w, who(ME));
    match open(&a, &dir) {
        Err(Error::Refused(r)) => {
            check!(r.name == "config" && r.why.contains("\"farm\"") && r.why.contains("\"shop\""), "refused {r:?}");
        }
        Err(e) => return Err(format!("refused, but not by name: {e}")),
        Ok(_) => return Err(String::from("the root of another project was opened")),
    }
    check!(!dir.join("data").exists(), "the open made data/");
    Ok(())
}

/// Every file under `dir` with its bytes, by its path there, sorted.
fn files_of(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        for e in fs::read_dir(&d).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                todo.push(p);
            } else {
                let name = p.strip_prefix(dir).unwrap().to_string_lossy().into_owned();
                out.push((name, fs::read(&p).unwrap()));
            }
        }
    }
    out.sort();
    out
}

/// `dir-lease.19` (SHELL 2.4): a root whose `project` names another
/// project is refused, naming both, before its record: nothing in it is
/// taken, renamed or written, so every file of it, the other project's
/// start among them, is as it was, byte for byte.
fn a_root_of_another_project_is_left_as_it_was() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    earlier_start(&dir, W3, 3, M3, &[(1, 100)]);
    fs::write(dir.join("project"), "6661726d\n").unwrap();
    let before = files_of(dir.path());
    let a = process(&w, who(ME));
    match open(&a, &dir) {
        Err(Error::Refused(r)) => {
            check!(r.name == "config" && r.why.contains("\"farm\"") && r.why.contains("\"shop\""), "refused {r:?}");
        }
        Err(e) => return Err(format!("refused, but not by name: {e}")),
        Ok(_) => return Err(String::from("the root of another project was opened")),
    }
    let after = files_of(dir.path());
    let names = |v: &[(String, Vec<u8>)]| v.iter().map(|(n, _)| n.clone()).collect::<Vec<_>>();
    check!(after == before, "the root changed: {:?} became {:?}", names(&before), names(&after));
    Ok(())
}

/// spec/DISK.md 3: a root of the older tree, its starts' files in
/// `e<k>/` and `retired-<k>/` at journal format 2, is refused
/// `dir-version`, naming a file of it, before its record: nothing in it is
/// read past that name, taken or written.
fn a_root_of_the_older_tree_is_refused_and_left_as_it_was() -> Result<(), String> {
    for folder in ["e3", "retired-3"] {
        let dir = Scratch::new();
        let w = World::new();
        fs::create_dir(dir.join(folder)).unwrap();
        fs::write(dir.join(folder).join("journal-3-1"), vec![0xab; 100]).unwrap();
        fs::write(dir.join("project"), "73686f70\n").unwrap();
        let before = files_of(dir.path());
        let a = process(&w, who(ME));
        match open(&a, &dir) {
            Err(Error::Refused(r)) => check!(
                r.name == "dir-version" && r.why.contains(&format!("{folder}/journal-3-1")),
                "{folder}: refused {r:?}"
            ),
            Err(e) => return Err(format!("{folder}: refused, but not by name: {e}")),
            Ok(_) => return Err(format!("{folder}: a root of the older tree was opened")),
        }
        check!(files_of(dir.path()) == before, "{folder}: the root changed");
        let file = dir.join(folder).join("journal-3-1");
        let read = a.log().into_iter().find(|c| c.path == file);
        check!(read.is_none(), "{folder}: its file was read: {read:?}");
    }
    Ok(())
}

/// spec/DISK.md 2.9: a root is the same root at another address: its id
/// stays, and its new start's record names the new address. (Today's
/// refusal of a dir whose boot record named another peer id goes: the peer
/// id is made from the root's id alone.)
fn a_root_at_another_address_is_the_same_root() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    let a = process(&w, who(ME));
    let (o, _) = open_as(&a, &dir, ADDRESS).map_err(|e| format!("not taken: {e}"))?;
    let id = o.member();
    o.release().map_err(|e| format!("release: {e}"))?;
    let (o, _) = open_as(&a, &dir, "127.0.0.1:4999").map_err(|e| format!("not taken at the new address: {e}"))?;
    check!(o.member() == id, "the root's id moved: {:?} became {:?}", id, o.member());
    check!(record_of(&dir, &o).ends_with(" address=127.0.0.1:4999\n"), "the record holds {:?}", record_of(&dir, &o));
    Ok(())
}

/// `dir-lease.19`: a root's first open writes `project`, the project's name
/// in hex on one line, and flushes it and the root before the start's
/// record.
fn a_first_open_writes_the_project() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    let a = process(&w, who(ME));
    let o = open(&a, &dir).map_err(|e| format!("not taken: {e}"))?;
    let text = fs::read_to_string(dir.join("project")).map_err(|e| format!("no project file: {e}"))?;
    check!(text == "73686f70\n", "project holds {text:?}");
    let log = a.log();
    let project = dir.join(&format!("project-{:016x}.new", o.word()));
    let flushed = log.iter().position(|c| c.op == Op::SyncAll && c.path == project);
    let named =
        flushed.and_then(|f| log[f..].iter().position(|c| c.op == Op::SyncDir && c.path == dir.path()).map(|k| f + k));
    let side = o.folder().join(format!("{:016x}.new", o.word()));
    let wrote = log.iter().position(|c| c.op == Op::WriteAllAt && c.path == side);
    check!(
        flushed.is_some() && named.is_some() && wrote > named,
        "project flushed at {flushed:?}, the root at {named:?}, the record written at {wrote:?}"
    );
    Ok(())
}

/// spec/DISK.md 2.2: the start's record goes whole: written to a side name,
/// flushed, linked onto `#log/<word>` and `#log/` flushed, before any other
/// file of the start is made.
fn the_record_is_whole_and_flushed_before_any_other_file() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    let a = process(&w, who(ME));
    let o = open(&a, &dir).map_err(|e| format!("not taken: {e}"))?;
    drop(o.create(&named(o.word(), "1")).map_err(|e| format!("{e}"))?);
    let folder = o.folder();
    let side = folder.join(format!("{:016x}.new", o.word()));
    let log = a.log();
    let at = |op: Op, path: &Path| log.iter().position(|c| c.op == op && c.path == path);
    let wrote = at(Op::WriteAllAt, &side);
    let flushed = at(Op::SyncAll, &side);
    let linked = at(Op::HardLink, &record_path(&dir, &o));
    let named =
        linked.and_then(|r| log[r..].iter().position(|c| c.op == Op::SyncDir && c.path == folder).map(|k| r + k));
    let other = log.iter().position(|c| c.op == Op::CreateNew && c.path.starts_with(folder) && c.path != side);
    check!(
        wrote.is_some() && flushed > wrote && linked > flushed && named > linked && other > named,
        "written {wrote:?}, flushed {flushed:?}, linked {linked:?}, log/ flushed {named:?}, another file {other:?}"
    );
    check!(
        !side.exists() && record_of(&dir, &o).starts_with("fero-lock 1 pid=4101 "),
        "the record {:?}",
        record_of(&dir, &o)
    );
    Ok(())
}

/// `disk-incarnation.2`: two starts that make the root's id at once agree
/// on one. The first is held just before its link onto `data/#id`, the
/// second makes the id meanwhile; the first then finds the name taken and
/// reads the second's. Off, the first's rename puts its own over it.
fn two_starts_at_once_agree_on_the_root_s_id() -> Result<(), String> {
    let dir = Arc::new(Scratch::new());
    let w = World::new();
    let a = process(&w, who(ME));
    let put = a.pause(&[Op::HardLink, Op::Rename], "#id*");
    let (a2, d2) = (Arc::clone(&a), Arc::clone(&dir));
    let first = thread::spawn(move || open(&a2, &d2));
    check!(put.arrived(), "the first start never came to its link");
    let made = clock_free_id(&dir)?;
    put.go();
    let o = joined(first, "the first start")?.map_err(|e| format!("the first start: {e}"))?;
    let kept = fs::read(dir.join("data").join("#id")).unwrap_or_default();
    check!(
        o.member() == made && kept == made,
        "the start took {:?}, data/#id holds {kept:?}, made {made:?}",
        o.member()
    );
    let sides: Vec<String> = fs::read_dir(dir.join("data"))
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| n.starts_with("#id-"))
        .collect();
    check!(sides.is_empty(), "side files left: {sides:?}");
    Ok(())
}

/// Makes `data/#id` as another start would, while one is held: a side file
/// hard-linked onto it. Gives its bytes.
fn clock_free_id(dir: &Scratch) -> Result<[u8; 16], String> {
    let made = [0x5a; 16];
    let side = dir.join("data").join("#id-other");
    fs::write(&side, made).map_err(|e| format!("{e}"))?;
    fs::hard_link(&side, dir.join("data").join("#id")).map_err(|e| format!("the other's link: {e}"))?;
    fs::remove_file(&side).map_err(|e| format!("{e}"))?;
    Ok(made)
}

/// An id file that does not hold 16 bytes is refused `dir-condemned`, and
/// left as it was.
fn an_id_file_of_another_length_is_refused() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    fs::create_dir_all(log_of(dir.path())).unwrap();
    fs::write(dir.join("data").join("#id"), [1u8; 15]).unwrap();
    let a = process(&w, who(ME));
    match open(&a, &dir) {
        Err(Error::Refused(r)) => check!(r.name == "dir-condemned" && r.why.contains("16 bytes"), "refused {r:?}"),
        Err(e) => return Err(format!("refused, but not by name: {e}")),
        Ok(_) => return Err(String::from("a root with a short id was opened")),
    }
    check!(fs::read(dir.join("data").join("#id")).unwrap_or_default() == [1u8; 15], "the id file changed");
    check!(records(&dir).is_empty(), "a record was left: {:?}", records(&dir));
    Ok(())
}

/// DISK 2.9: a root with no `#id` that has a start's file, a table's folder
/// or a note is refused, naming `data/#id`, and is given no new id: each
/// file in it is the old one's, so every table would be broken. One with
/// nothing in it but what a first start makes before its id is opened.
fn a_root_whose_id_file_is_gone_is_refused() -> Result<(), String> {
    let word = "00000000000000aa";
    let made = ["#log/00000000000000aa", "#log/00000000000000aa-1", "orders/0/hold-1", "#held/orders"];
    let nothing = format!("#id-{word}.new");
    for (left, refused) in made.map(|m| (m, true)).into_iter().chain([(&*nothing, false)]) {
        let dir = Scratch::new();
        let path = dir.join("data").join(left);
        fs::create_dir_all(log_of(dir.path())).unwrap();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "x").unwrap();
        let said = match open(&process(&World::new(), who(ME)), &dir) {
            Err(Error::Refused(r)) => r.to_string(),
            Err(e) => return Err(format!("{left}: refused, but not by name: {e}")),
            Ok(_) => String::new(),
        };
        let id = dir.join("data").join("#id");
        if refused {
            let named = said.starts_with("dir-condemned (129): ") && said.contains("data/#id is not there");
            check!(named && !id.exists(), "{left} is there and no #id: {said:?}, a new id made {}", id.exists());
        } else {
            check!(said.is_empty(), "{left} alone is there: {said:?}");
        }
    }
    Ok(())
}

/// The same, of two starts at once: the first finds no `#id`, then the
/// second makes it, and its record. The first takes that id: what it finds
/// in the root by now is no sign that an id is gone.
fn a_start_that_another_overtakes_at_its_id_takes_that_id() -> Result<(), String> {
    let (dir, w) = (Arc::new(Scratch::new()), World::new());
    let a = process(&w, who(ME));
    let read = a.pause(&[Op::List], "data");
    let (a2, d2) = (Arc::clone(&a), Arc::clone(&dir));
    let first = thread::spawn(move || open(&a2, &d2));
    check!(read.arrived(), "the first start never looks at what the root holds");
    let second = open(&process(&w, who(OTHER)), &dir).map_err(|e| format!("the second start: {e}"))?;
    read.go();
    let first = joined(first, "the first start")?.map_err(|e| format!("the first start: {e}"))?;
    check!(first.member() == second.member(), "two ids: {:?} and {:?}", first.member(), second.member());
    Ok(())
}

/// spec/DISK.md 2.12: a root on a file system with no hard links, a new one
/// or one copied there whole, is refused `config`, naming the folder and
/// what it lacks.
fn a_file_system_with_no_hard_links_is_refused_by_name() -> Result<(), String> {
    let copied = Scratch::new();
    drop(dir::open(Arc::new(RealDisk), copied.path(), &opts(), hook().0).map_err(|e| e.to_string())?);
    for (what, dir) in [("a new root", Scratch::new()), ("a copied root", copied)] {
        for errno in [nix::errno::Errno::EPERM, nix::errno::Errno::EOPNOTSUPP] {
            let hook = move |op, _: &Path| match op {
                Op::HardLink => Err(std::io::Error::from_raw_os_error(errno as i32)),
                _ => Ok(()),
            };
            let said = dir::open(Arc::new(Hooked { hook, free: None }), dir.path(), &opts(), super::hook().0);
            let said = said.map(drop).map_err(|e| ::io::Refused::from(e).to_string()).err().unwrap_or_default();
            let named = said.starts_with("config (120): ") && said.contains(&*dir.path().to_string_lossy());
            check!(named && said.contains("no hard links"), "{what}, {errno}: {said:?}");
        }
    }
    Ok(())
}

/// spec/DISK.md 2.12: a root on a network file system is refused `config`
/// before its record, naming the folder and the kind; nothing is made.
fn a_network_file_system_is_refused_before_the_record() -> Result<(), String> {
    for (magic, kind) in [(0x6969, "NFS"), (0xff53_4d42, "CIFS"), (0x6573_5546, "FUSE"), (0x0102_1997, "9p")] {
        let dir = Scratch::new();
        let w = World::new();
        let a = process(&w, who(ME));
        a.kind(magic);
        match open(&a, &dir) {
            Err(Error::Refused(r)) => check!(
                r.name == "config" && r.why.contains(&format!("on a {kind} file system")),
                "{kind}: refused {r:?}"
            ),
            Err(e) => return Err(format!("{kind}: refused, but not by name: {e}")),
            Ok(_) => return Err(format!("{kind}: a root on {kind} was opened")),
        }
        check!(!dir.join("data").exists(), "{kind}: the open made a file");
    }
    Ok(())
}

/// `.14`: a start makes only names that carry its word.
fn only_own_word_names_are_made() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    let a = process(&w, who(ME));
    let o = open(&a, &dir).map_err(|e| format!("not taken: {e}"))?;
    check!(o.create(&named(o.word(), "1")).is_ok(), "its own name refused");
    let other = named(o.word() ^ 1, "1");
    let r = o.create(&other);
    check!(r.as_ref().is_err_and(|e| e.kind() == std::io::ErrorKind::InvalidInput), "another word's name: {r:?}");
    check!(!o.folder().join(&other).exists(), "another word's file made");
    Ok(())
}

/// `.18`: a roll makes a new file and unlinks the old: a reader of the old
/// file reads it whole.
fn roll_leaves_a_reader_whole() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    let a = process(&w, who(ME));
    let o = open(&a, &dir).map_err(|e| format!("not taken: {e}"))?;
    let (one, two) = (named(o.word(), "x-1"), named(o.word(), "x-2"));
    drop(o.create(&one).map_err(|e| format!("{e}"))?);
    let old = o.folder().join(&one);
    fs::write(&old, [7u8; 100]).unwrap();
    let mut reader = fs::File::open(&old).unwrap();
    o.roll(&one, &two, 40).map_err(|e| format!("roll: {e}"))?;
    let mut all = Vec::new();
    reader.read_to_end(&mut all).unwrap();
    check!(all.len() == 100, "the reader read {} of 100", all.len());
    let new = fs::read(o.folder().join(&two)).unwrap_or_default();
    check!(new == [7u8; 40] && !old.exists(), "the new file holds {} bytes", new.len());
    Ok(())
}

/// `.18`, `journal.11`: the power goes just after a roll removes the old
/// file, and keeps that removal while it loses every other change of a name
/// not flushed. The new file and its name were flushed before the removal,
/// so the kept bytes are still there.
fn roll_survives_a_power_cut() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    let a = process(&w, who(ME));
    let o = open(&a, &dir).map_err(|e| format!("not taken: {e}"))?;
    let (one, two) = (named(o.word(), "x-1"), named(o.word(), "x-2"));
    a.cut_after(Op::RemoveFile, &one, Keep::Removals);
    let h = o.create(&one).map_err(|e| format!("{e}"))?;
    let made = a.write_all_at(&h, 0, &[7u8; 100]).and_then(|()| a.sync_data(&h)).and_then(|()| a.sync_dir(o.folder()));
    made.map_err(|e| format!("{one}: {e}"))?;
    let r = o.roll(&one, &two, 40);
    check!(r.is_err(), "the roll ran past the cut");
    let (old, new) = (o.folder().join(&one), o.folder().join(&two));
    let (old, new) = (fs::read(old).unwrap_or_default(), fs::read(new).unwrap_or_default());
    check!(
        new == [7u8; 40] || old == [7u8; 100],
        "both lost: the old holds {} bytes, the new {}",
        old.len(),
        new.len()
    );
    Ok(())
}

/// The modified time of a file, as nanoseconds since 1970.
fn touched(path: &Path) -> u128 {
    let t = fs::metadata(path).and_then(|m| m.modified()).unwrap();
    t.duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
}

/// Joins a process's thread, a panic as a message.
fn joined<T>(t: thread::JoinHandle<T>, who: &str) -> Result<T, String> {
    t.join().map_err(|_| format!("{who} panicked"))
}
