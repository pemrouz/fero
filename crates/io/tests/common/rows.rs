//! The rows of the lease table (spec/SHELL.md 5.3): lock states (none,
//! live, stale by pid, stale by lease, another machine's, a marker held, a
//! marker stale) against what a starting process does, and an open's steps
//! after the lock: the root's id, the start's record, and the files of the
//! earlier starts (spec/DISK.md 2.1, 2.2). Each row is a root on a real
//! temporary folder, and one or more processes, each a `FaultDisk` with its
//! own planted identity.

use std::fs;
use std::io::Read;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use ::io::dir::Opened;
use ::io::disk::{Disk, Hooked, RealDisk};

use super::fault::{Keep, Op, Who, World};
use super::*;
use crate::check;

/// Every row, by name.
pub const ROWS: &[(&str, Row)] = &[
    (
        "an_empty_root_takes_epoch_1_and_makes_its_id_and_record",
        an_empty_root_takes_epoch_1_and_makes_its_id_and_record,
    ),
    ("a_root_of_another_project_is_refused_naming_both", a_root_of_another_project_is_refused_naming_both),
    ("a_root_of_another_project_is_left_as_it_was", a_root_of_another_project_is_left_as_it_was),
    ("a_root_at_another_address_is_the_same_root", a_root_at_another_address_is_the_same_root),
    ("a_first_open_writes_the_project", a_first_open_writes_the_project),
    ("bad_dials_are_refused_before_the_disk", bad_dials_are_refused_before_the_disk),
    ("record_goes_whole_by_a_side_file", record_goes_whole_by_a_side_file),
    ("crash_while_writing_leaves_no_lock", crash_while_writing_leaves_no_lock),
    ("lock_reads_whole_after_a_power_cut", lock_reads_whole_after_a_power_cut),
    ("live_holder_refuses_before_any_read", live_holder_refuses_before_any_read),
    ("live_pid_in_this_namespace_refuses", live_pid_in_this_namespace_refuses),
    ("foreign_machine_refused_however_old", foreign_machine_refused_however_old),
    ("unknown_machine_after_another_boot_is_foreign", unknown_machine_after_another_boot_is_foreign),
    ("two_machines_with_no_id_are_never_one", two_machines_with_no_id_are_never_one),
    ("this_machine_after_a_reboot_is_judged_by_lease", this_machine_after_a_reboot_is_judged_by_lease),
    ("dead_pid_is_taken_at_once", dead_pid_is_taken_at_once),
    ("pid_reused_is_stale", pid_reused_is_stale),
    ("zombie_is_stale", zombie_is_stale),
    ("dead_state_is_stale", dead_state_is_stale),
    ("pid_ending_during_the_read_is_dead", pid_ending_during_the_read_is_dead),
    ("dead_by_pid_but_touched_is_taken", dead_by_pid_but_touched_is_taken),
    ("other_namespace_touching_holder_refuses", other_namespace_touching_holder_refuses),
    ("other_namespace_quiet_lease_is_taken_whatever_its_pid", other_namespace_quiet_lease_is_taken_whatever_its_pid),
    ("forward_clock_step_still_watches_a_lease_holder", forward_clock_step_still_watches_a_lease_holder),
    ("unreadable_lock_is_never_taken", unreadable_lock_is_never_taken),
    ("marker_held_refuses", marker_held_refuses),
    ("marker_stale_is_moved_and_the_lock_taken", marker_stale_is_moved_and_the_lock_taken),
    ("two_heirs_one_holds", two_heirs_one_holds),
    ("heir_paused_before_its_marker_gives_way", heir_paused_before_its_marker_gives_way),
    ("stale_marker_race_one_holds", stale_marker_race_one_holds),
    ("three_heirs_and_a_stale_marker_one_holds", three_heirs_and_a_stale_marker_one_holds),
    ("heir_gives_way_to_a_touch_after_its_watch", heir_gives_way_to_a_touch_after_its_watch),
    ("marker_touched_ahead_of_the_clock_is_moved", marker_touched_ahead_of_the_clock_is_moved),
    ("release_during_a_takeover_leaves_the_lock", release_during_a_takeover_leaves_the_lock),
    ("release_removes_its_own_record", release_removes_its_own_record),
    ("release_leaves_a_record_not_its_own", release_leaves_a_record_not_its_own),
    ("lease_thread_keeps_touching", lease_thread_keeps_touching),
    ("lease_thread_stops_on_a_foreign_record", lease_thread_stops_on_a_foreign_record),
    ("lease_thread_stops_when_the_lock_is_gone", lease_thread_stops_when_the_lock_is_gone),
    ("epoch_is_one_past_every_name_and_record", epoch_is_one_past_every_name_and_record),
    ("epoch_is_one_past_a_markers_claim", epoch_is_one_past_a_markers_claim),
    ("a_paused_start_takes_no_epoch_behind_a_life_that_ended", a_paused_start_takes_no_epoch_behind_a_life_that_ended),
    ("a_paused_heir_takes_no_epoch_behind_a_life_that_died", a_paused_heir_takes_no_epoch_behind_a_life_that_died),
    ("a_paused_heir_takes_no_epoch_behind_the_lock_it_takes", a_paused_heir_takes_no_epoch_behind_the_lock_it_takes),
    ("a_failed_open_leaves_the_dir_free", a_failed_open_leaves_the_dir_free),
    ("only_own_word_names_are_made", only_own_word_names_are_made),
    ("a_root_of_the_older_tree_is_refused_and_left_as_it_was", a_root_of_the_older_tree_is_refused_and_left_as_it_was),
    ("the_record_is_whole_and_flushed_before_any_other_file", the_record_is_whole_and_flushed_before_any_other_file),
    ("the_record_is_touched_with_the_lock", the_record_is_touched_with_the_lock),
    ("two_starts_at_once_agree_on_the_root_s_id", two_starts_at_once_agree_on_the_root_s_id),
    ("an_id_file_of_another_length_is_refused", an_id_file_of_another_length_is_refused),
    ("a_network_file_system_is_refused_before_the_lock", a_network_file_system_is_refused_before_the_lock),
    ("a_start_with_no_record_is_gone", a_start_with_no_record_is_gone),
    ("earlier_reads_stop_at_the_sizes_taken_once", earlier_reads_stop_at_the_sizes_taken_once),
    ("an_earlier_start_opens_only_its_own_names", an_earlier_start_opens_only_its_own_names),
    ("two_earlier_starts_are_each_read_to_their_sizes", two_earlier_starts_are_each_read_to_their_sizes),
    ("roll_leaves_a_reader_whole", roll_leaves_a_reader_whole),
    ("roll_survives_a_power_cut", roll_survives_a_power_cut),
];

const ME: u32 = 4101;
const OTHER: u32 = 4102;
const M3: [u8; 16] = [3; 16];

/// The earlier starts an open gave, as (epoch, word).
fn starts_of(o: &Opened) -> Vec<(u64, u64)> {
    o.retired.iter().map(|r| (r.epoch(), r.word())).collect()
}

/// The record `data/#log/<word>` of this start, as it reads now.
fn record_of(dir: &Scratch, o: &Opened) -> String {
    fs::read_to_string(log_of(dir.path()).join(format!("{:016x}", o.life.word()))).unwrap_or_default()
}

/// The earlier start of the rows: word 3, which held the lock at epoch 3.
const W3: u64 = word(3);

/// A stale lock: process 4100 of this namespace, not running, untouched
/// for an hour, at epoch 3.
fn stale_lock(dir: &Scratch) -> String {
    let l = lock_line(&who(4100), 3);
    plant(dir, "lock", &l, OLD);
    l
}

// ---- none ----

/// An empty root: the lock is taken at epoch 1, `data/#id` holds the root's
/// 16 bytes, `data/#log/<word>` the lock's line with the address, the start
/// has its recording folder under `runs/`, and no earlier start is given.
fn an_empty_root_takes_epoch_1_and_makes_its_id_and_record() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    let a = process(&w, who(ME));
    let o = open(&a, &dir).map_err(|e| format!("not taken: {e}"))?;
    check!(o.life.epoch() == 1, "epoch {}", o.life.epoch());
    check!(lock_now(&dir) == o.life.lease().record_line(), "the lock holds {:?}", lock_now(&dir));
    let id = fs::read(dir.join("data").join("#id")).unwrap_or_default();
    check!(id == o.life.member() && o.life.member() != [0; 16], "data/#id holds {id:?}");
    let want = format!("{} address={ADDRESS}\n", o.life.lease().record_line().trim_end());
    check!(record_of(&dir, &o) == want, "the record holds {:?}", record_of(&dir, &o));
    check!(o.retired.is_empty(), "earlier starts {:?}", starts_of(&o));
    check!(o.life.runs().parent() == Some(dir.join("runs").as_path()), "its recording is at {:?}", o.life.runs());
    check!(o.life.runs().is_dir(), "no recording folder");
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
    let me = ::io::lease::Me::read(&*d).map_err(|e| format!("me: {e}"))?;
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
        let r = ::io::lease::take(&*d, dir.path(), &me, dials);
        check!(matches!(&r, Err(Error::Disk(e)) if e.kind() == std::io::ErrorKind::InvalidInput), "{dials:?}: taken");
        check!(a.log().len() == calls, "{dials:?}: the disk was touched: {:?}", &a.log()[calls..]);
    }
    check!(!dir.join("lock").exists(), "a lock was made");
    Ok(())
}

/// `.1`: the record is written to a side file and linked onto `lock`; the
/// name `lock` is never written.
fn record_goes_whole_by_a_side_file() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    let a = process(&w, who(ME));
    let o = open(&a, &dir).map_err(|e| format!("not taken: {e}"))?;
    let log = a.log();
    let lock = dir.join("lock");
    check!(
        !log.iter().any(|c| c.path == lock && c.op != Op::HardLink && c.op != Op::OpenRead && c.op != Op::ReadSmall),
        "lock written by name: {log:?}"
    );
    let side = log.iter().position(|c| c.op == Op::WriteAllAt && c.path.to_string_lossy().contains("/lock.1.4101."));
    let link = log.iter().position(|c| c.op == Op::HardLink && c.path == lock);
    check!(side.is_some() && link.is_some() && side < link, "no side file before the link: {log:?}");
    check!(lock_now(&dir) == o.life.lease().record_line(), "the lock holds {:?}", lock_now(&dir));
    Ok(())
}

/// `.1`: a process that crashes while it writes its record leaves no lock,
/// so the next one takes the dir.
fn crash_while_writing_leaves_no_lock() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    let a = process(&w, who(ME));
    a.crash_at(Op::WriteAllAt, "lock*");
    let r = open(&a, &dir);
    check!(r.is_err(), "the crashed open took the dir");
    w.kill(ME);
    let b = process(&w, who(OTHER));
    let r = open(&b, &dir);
    check!(r.is_ok(), "the next process: {}", shown(&r));
    Ok(())
}

/// `.1`: the power goes just after the lock is linked and its folder
/// flushed. The record's bytes were flushed before the link, so the lock
/// reads whole, and the next process, finding its holder dead, takes the
/// dir. A record not flushed would leave an empty lock, refused for ever.
fn lock_reads_whole_after_a_power_cut() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    let a = process(&w, who(ME));
    // The cut is at the flush of the dir's own folder, which the lock's
    // link changed.
    let folder = dir.path().file_name().and_then(|n| n.to_str()).expect("a dir's name").to_owned();
    a.cut_after(Op::SyncDir, &folder, Keep::Nothing);
    let r = open(&a, &dir);
    check!(r.is_err(), "the open ran past the cut");
    check!(lock_now(&dir).starts_with("fero-lock 1 pid=4101 "), "the lock holds {:?}", lock_now(&dir));
    w.kill(ME);
    let b = process(&w, who(OTHER));
    let r = open(&b, &dir);
    check!(r.is_ok(), "the next process: {}", shown(&r));
    Ok(())
}

// ---- live ----

/// `.2`: a live holder refuses the start before it reads any file of the
/// earlier starts but their records, whose epochs the take counts.
fn live_holder_refuses_before_any_read() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    earlier_start(&dir, W3, 3, M3, &[(1, 100)]);
    let _holder = process(&w, who(OTHER));
    plant(&dir, "lock", &lock_line(&who(OTHER), 3), NOW);
    let a = process(&w, who(ME));
    let r = open(&a, &dir);
    check!(held_off(&r), "not refused dir-held: {}", shown(&r));
    let log = log_of(dir.path());
    let record = log.join(format!("{W3:016x}"));
    let read = a.log().into_iter().find(|c| c.path.starts_with(&log) && c.path != log && c.path != record);
    check!(read.is_none(), "read a file of an earlier start before the lock: {read:?}");
    Ok(())
}

/// `.4`: a holder in this namespace whose pid runs with its start time is
/// live, however old its touch.
fn live_pid_in_this_namespace_refuses() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    let _holder = process(&w, who(OTHER));
    let l = lock_line(&who(OTHER), 3);
    plant(&dir, "lock", &l, OLD);
    let a = process(&w, who(ME));
    let r = open(&a, &dir);
    check!(held_off(&r), "not refused: {}", shown(&r));
    check!(lock_now(&dir) == l, "the lock changed");
    Ok(())
}

// ---- another machine ----

/// `.3`: a lock from another machine is never taken, however old.
fn foreign_machine_refused_however_old() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    let far = Who { boot: "boot-b".into(), host: Some("host-b".into()), ..who(4100) };
    let l = lock_line(&far, 3);
    plant(&dir, "lock", &l, OLD);
    let a = process(&w, who(ME));
    let r = open(&a, &dir);
    check!(held_off(&r), "not refused: {}", shown(&r));
    check!(lock_now(&dir) == l, "the lock changed");
    Ok(())
}

/// A record of another boot from a machine with no machine id cannot be
/// told from another machine's: never taken.
fn unknown_machine_after_another_boot_is_foreign() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    let far = Who { boot: "boot-b".into(), host: None, ..who(4100) };
    plant(&dir, "lock", &lock_line(&far, 3), OLD);
    let a = process(&w, who(ME));
    let r = open(&a, &dir);
    check!(held_off(&r), "not refused: {}", shown(&r));
    Ok(())
}

/// `.3`: two machines that both have no machine id (`-`) are never taken
/// for one: a record of another boot from such a machine is refused.
fn two_machines_with_no_id_are_never_one() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    let far = Who { boot: "boot-b".into(), host: None, ..who(4100) };
    plant(&dir, "lock", &lock_line(&far, 3), OLD);
    let a = process(&w, Who { host: None, ..who(ME) });
    let r = open(&a, &dir);
    check!(held_off(&r), "not refused: {}", shown(&r));
    Ok(())
}

/// A record of this machine's earlier boot is judged by its lease: an
/// hour untouched, it is taken.
fn this_machine_after_a_reboot_is_judged_by_lease() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    let before = Who { boot: "boot-0".into(), ..who(ME) };
    plant(&dir, "lock", &lock_line(&before, 3), OLD);
    let a = process(&w, who(ME));
    let o = open(&a, &dir).map_err(|e| format!("not taken: {e}"))?;
    check!(o.life.epoch() == 4, "epoch {}", o.life.epoch());
    Ok(())
}

// ---- stale by pid ----

/// `.4`: a holder of this namespace whose pid is gone, touched just now, is
/// taken at once, with no watch for the rest of its lease: under the
/// shell's dials, well within a quarter of a touch (1 s).
fn dead_pid_is_taken_at_once() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    earlier_start(&dir, W3, 3, M3, &[]);
    plant(&dir, "lock", &lock_line(&who(OTHER), 3), NOW);
    let a = process(&w, who(ME));
    let d: Arc<dyn Disk> = Arc::clone(&a) as Arc<dyn Disk>;
    let t0 = std::time::Instant::now();
    let o = dir::open(d, dir.path(), &Opts { dials: Dials::SHELL, ..opts() }, hook().0);
    let took = t0.elapsed();
    let o = o.map_err(|e| format!("not taken: {e}"))?;
    check!(took < Duration::from_nanos(Dials::SHELL.touch_ns / 4), "taken after {took:?}");
    check!(o.life.epoch() == 4, "epoch {}", o.life.epoch());
    check!(starts_of(&o) == [(3, W3)], "earlier starts {:?}", starts_of(&o));
    Ok(())
}

/// `.4`: a pid that runs with another start time is another process: the
/// holder is gone, judged by its pid alone, though touched just now.
fn pid_reused_is_stale() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    w.run(OTHER, 99_999);
    plant(&dir, "lock", &lock_line(&who(OTHER), 3), NOW);
    let a = process(&w, who(ME));
    let r = open(&a, &dir);
    check!(r.is_ok(), "not taken: {}", shown(&r));
    Ok(())
}

/// `.4`: a zombie, ended and not reaped, does not live.
fn zombie_is_stale() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    w.zombie(OTHER, who(OTHER).start);
    plant(&dir, "lock", &lock_line(&who(OTHER), 3), OLD);
    let a = process(&w, who(ME));
    let r = open(&a, &dir);
    check!(r.is_ok(), "not taken: {}", shown(&r));
    Ok(())
}

/// `.4`: a process in state `X`, dead and about to go, does not live.
fn dead_state_is_stale() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    w.dead(OTHER, who(OTHER).start);
    plant(&dir, "lock", &lock_line(&who(OTHER), 3), OLD);
    let a = process(&w, who(ME));
    let r = open(&a, &dir);
    check!(r.is_ok(), "not taken: {}", shown(&r));
    Ok(())
}

/// `.4`: a holder that ends while its `/proc` entry is read fails the read
/// with "no such process": it is dead, and the lock is taken, not refused
/// as a disk error.
fn pid_ending_during_the_read_is_dead() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    w.ending(OTHER);
    plant(&dir, "lock", &lock_line(&who(OTHER), 3), OLD);
    let a = process(&w, who(ME));
    let r = open(&a, &dir);
    check!(r.is_ok(), "not taken: {}", shown(&r));
    Ok(())
}

/// `.4`: a holder judged dead by its pid is not watched, so a touch of its
/// lock after the start began saves it no more than its pid does: the
/// start takes the dir.
fn dead_by_pid_but_touched_is_taken() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    let l = lock_line(&who(OTHER), 3);
    plant(&dir, "lock", &l, NOW);
    let lock = dir.join("lock");
    let toucher = thread::spawn(move || {
        thread::sleep(Duration::from_millis(40));
        touch_ago(&lock, Duration::ZERO);
    });
    let a = process(&w, who(ME));
    let r = open(&a, &dir);
    let _ = toucher.join();
    let o = r.map_err(|e| format!("not taken: {e}"))?;
    check!(lock_now(&dir) == o.life.lease().record_line(), "the lock holds {:?}", lock_now(&dir));
    Ok(())
}

// ---- stale by lease ----

/// `.6`: a holder in another namespace that goes on touching is live: the
/// watch sees its touch.
fn other_namespace_touching_holder_refuses() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    let b = process(&w, who_ns2(4103));
    let (held, lost) = open_with(&b, &dir).map_err(|e| format!("the holder: {e}"))?;
    let a = process(&w, who(ME));
    let r = open(&a, &dir);
    check!(held_off(&r), "not refused: {}", shown(&r));
    check!(lost_of(&lost).is_none(), "the holder lost its lease");
    check!(lock_now(&dir) == held.life.lease().record_line(), "the lock changed");
    Ok(())
}

/// `.5`: a holder in another namespace untouched for a whole lease is
/// stale, even when a process here has its pid and start time.
fn other_namespace_quiet_lease_is_taken_whatever_its_pid() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    let there = who_ns2(4103);
    w.run(there.pid, there.start);
    plant(&dir, "lock", &lock_line(&there, 3), OLD);
    let a = process(&w, who(ME));
    let r = open(&a, &dir);
    check!(r.is_ok(), "not taken: {}", shown(&r));
    Ok(())
}

/// Gap 5: after a forward step of the wall clock every touch looks a lease
/// old. A holder in another namespace that goes on touching is still
/// watched for two touches and a poll, and seen: the start gives way.
fn forward_clock_step_still_watches_a_lease_holder() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    let b = process(&w, who_ns2(4103));
    b.touches_behind(OLD);
    let (held, lost) = open_with(&b, &dir).map_err(|e| format!("the holder: {e}"))?;
    let lock = dir.join("lock");
    let until = std::time::Instant::now() + Duration::from_secs(2);
    while fs::metadata(&lock).and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().unwrap_or_default() < LEASE_D) {
        check!(std::time::Instant::now() < until, "the holder never touched its lock");
        thread::sleep(Duration::from_millis(1));
    }
    let a = process(&w, who(ME));
    let r = open(&a, &dir);
    check!(held_off(&r), "not refused: {}", shown(&r));
    check!(lost_of(&lost).is_none(), "the holder lost its lease");
    check!(lock_now(&dir) == held.life.lease().record_line(), "the lock changed");
    Ok(())
}

/// One lease, as a span.
const LEASE_D: Duration = Duration::from_nanos(LEASE);

/// A lock line the start cannot read is never taken.
fn unreadable_lock_is_never_taken() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    plant(&dir, "lock", "garbage\n", OLD);
    let a = process(&w, who(ME));
    let r = open(&a, &dir);
    check!(held_off(&r), "not refused: {}", shown(&r));
    check!(lock_now(&dir) == "garbage\n", "the lock changed");
    Ok(())
}

// ---- markers ----

/// A live heir's marker refuses the start, and nothing is moved.
fn marker_held_refuses() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    let l = stale_lock(&dir);
    let _heir = process(&w, who(4103));
    let m = marker_line(&who(4103), 4);
    plant(&dir, "takeover", &m, NOW);
    let a = process(&w, who(ME));
    let r = open(&a, &dir);
    check!(held_off(&r), "not refused: {}", shown(&r));
    check!(lock_now(&dir) == l, "the lock changed");
    check!(fs::read_to_string(dir.join("takeover")).unwrap_or_default() == m, "the marker changed");
    Ok(())
}

/// `.11`: a stale marker is moved by a rename and a look, never by a plain
/// unlink, and the lock is taken.
fn marker_stale_is_moved_and_the_lock_taken() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    stale_lock(&dir);
    plant(&dir, "takeover", &marker_line(&who(4105), 4), OLD);
    let a = process(&w, who(ME));
    let o = open(&a, &dir).map_err(|e| format!("not taken: {e}"))?;
    check!(lock_now(&dir) == o.life.lease().record_line(), "the lock holds {:?}", lock_now(&dir));
    check!(!dir.join("takeover").exists(), "a marker is left");
    let marker = dir.join("takeover");
    let log = a.log();
    check!(log.iter().any(|c| c.op == Op::Rename && c.path == marker), "the marker was not renamed: {log:?}");
    check!(!log.iter().any(|c| c.op == Op::RemoveFile && c.path == marker), "the marker was unlinked by name");
    Ok(())
}

/// `.9`: two heirs of one stale lock; one pauses under its marker, between
/// its second look and its removal. Exactly one holds the dir.
fn two_heirs_one_holds() -> Result<(), String> {
    let dir = Arc::new(Scratch::new());
    let w = World::new();
    stale_lock(&dir);
    let a = process(&w, who(ME));
    let pause = a.pause(&[Op::RemoveFile], "lock");
    let (a2, d2) = (Arc::clone(&a), Arc::clone(&dir));
    let first = thread::spawn(move || open(&a2, &d2));
    check!(pause.arrived(), "the first heir never came to its removal");
    let b = process(&w, who(OTHER));
    let second = open(&b, &dir);
    pause.go();
    let first = first.join().map_err(|_| "the first heir panicked".to_string())?;
    check!(first.is_ok() != second.is_ok(), "first: {}; second: {}", shown(&first), shown(&second));
    let holder = first.as_ref().or(second.as_ref()).map_err(|_| "no holder".to_string())?;
    check!(lock_now(&dir) == holder.life.lease().record_line(), "the lock is not the holder's");
    Ok(())
}

/// `.10`: an heir that judged the lock stale, then paused before its
/// marker, finds another holder under the marker, and gives way.
fn heir_paused_before_its_marker_gives_way() -> Result<(), String> {
    let dir = Arc::new(Scratch::new());
    let w = World::new();
    stale_lock(&dir);
    let a = process(&w, who(ME));
    let pause = a.pause(&[Op::CreateNew], "takeover*");
    let (a2, d2) = (Arc::clone(&a), Arc::clone(&dir));
    let first = thread::spawn(move || open(&a2, &d2));
    check!(pause.arrived(), "the first heir never came to its marker");
    let b = process(&w, who(OTHER));
    let second = open(&b, &dir);
    pause.go();
    let first = first.join().map_err(|_| "the first heir panicked".to_string())?;
    let second = second.map_err(|e| format!("the second heir: {e}"))?;
    check!(held_off(&first), "the first heir: {}", shown(&first));
    check!(lock_now(&dir) == second.life.lease().record_line(), "the lock is not the holder's");
    Ok(())
}

/// `.11`: two heirs meet a stale marker; the first pauses before it moves
/// it (before its hold, or its rename), the second moves it, claims its
/// own and pauses before it removes the lock. The first must not move the
/// second's marker: one holds.
fn stale_marker_race_one_holds() -> Result<(), String> {
    let dir = Arc::new(Scratch::new());
    let w = World::new();
    stale_lock(&dir);
    plant(&dir, "takeover", &marker_line(&who(4105), 4), OLD);
    let a = process(&w, who(ME));
    let pa = a.pause(&[Op::Hold, Op::Rename, Op::RemoveFile], "takeover");
    let (a2, d2) = (Arc::clone(&a), Arc::clone(&dir));
    let first = thread::spawn(move || open(&a2, &d2));
    check!(pa.arrived(), "the first heir never came to the marker");
    let b = process(&w, who(OTHER));
    let pb = b.pause(&[Op::RemoveFile], "lock");
    let (b2, d3) = (Arc::clone(&b), Arc::clone(&dir));
    let second = thread::spawn(move || open(&b2, &d3));
    check!(pb.arrived(), "the second heir never came to its removal");
    pa.go();
    let first = first.join().map_err(|_| "the first heir panicked".to_string())?;
    pb.go();
    let second = second.join().map_err(|_| "the second heir panicked".to_string())?;
    check!(first.is_ok() != second.is_ok(), "first: {}; second: {}", shown(&first), shown(&second));
    let holder = first.as_ref().or(second.as_ref()).map_err(|_| "no holder".to_string())?;
    check!(lock_now(&dir) == holder.life.lease().record_line(), "the lock is not the holder's");
    Ok(())
}

/// Whether `p`'s call was reached before `t` ended. Waits up to 5 s.
fn came_first<T>(p: &fault::Pause, t: &thread::JoinHandle<T>) -> bool {
    for _ in 0..5000 {
        if p.try_arrived() {
            return true;
        }
        if t.is_finished() {
            return p.try_arrived();
        }
        thread::sleep(Duration::from_millis(1));
    }
    false
}

/// Joins a process's thread, a panic as a message.
fn joined<T>(t: thread::JoinHandle<T>, who: &str) -> Result<T, String> {
    t.join().map_err(|_| format!("{who} panicked"))
}

/// `.9`, `.11`: three heirs and a stale marker. The second judges the
/// marker stale and pauses before it acts on it; the first moves the
/// marker, claims its own and pauses before it removes the lock; then the
/// second wakes. Were the second to take the first's marker away to look at
/// it, the third would claim a marker in that moment, and two heirs would
/// each hold one. Whatever the order, one heir holds the dir and the lock
/// is its.
fn three_heirs_and_a_stale_marker_one_holds() -> Result<(), String> {
    let dir = Arc::new(Scratch::new());
    let w = World::new();
    stale_lock(&dir);
    plant(&dir, "takeover", &marker_line(&who(4105), 4), OLD);
    let (a, b, c) = (process(&w, who(ME)), process(&w, who(OTHER)), process(&w, who(4103)));
    let pb = b.pause(&[Op::Hold, Op::Rename, Op::RemoveFile], "takeover");
    // Where the second would look at a marker it took away.
    let pb2 = b.pause(&[Op::ReadSmall, Op::FileIdOf], "takeover.*");
    let (b2, d2) = (Arc::clone(&b), Arc::clone(&dir));
    let second = thread::spawn(move || open(&b2, &d2));
    check!(pb.arrived(), "the second heir never came to the marker");
    let pa = a.pause(&[Op::RemoveFile], "lock");
    let (a2, d3) = (Arc::clone(&a), Arc::clone(&dir));
    let first = thread::spawn(move || open(&a2, &d3));
    check!(pa.arrived(), "the first heir never came to its removal of the lock");
    pb.go();
    let second_looks = came_first(&pb2, &second);
    // The third comes now: in the second's moment, if it has one.
    let pc = c.pause(&[Op::RemoveFile], "lock");
    let (c2, d4) = (Arc::clone(&c), Arc::clone(&dir));
    let third = thread::spawn(move || open(&c2, &d4));
    let third_paused = came_first(&pc, &third);
    pb2.go();
    let second = joined(second, "the second heir")?;
    pa.go();
    let first = joined(first, "the first heir")?;
    pc.go();
    let third = joined(third, "the third heir")?;
    let held: Vec<&Opened> = [&first, &second, &third].into_iter().filter_map(|r| r.as_ref().ok()).collect();
    check!(
        held.len() == 1,
        "{} hold (the second took a marker away: {second_looks}; the third paused under one: {third_paused}): \
         first: {}; second: {}; third: {}",
        held.len(),
        shown(&first),
        shown(&second),
        shown(&third)
    );
    check!(held.iter().all(|o| lock_now(&dir) == o.life.lease().record_line()), "the lock is not the holder's");
    Ok(())
}

/// `.5`, `.10`: a holder judged by its lease pauses past it, and wakes and
/// touches its lock after the heir's watch and before the heir's marker.
/// Under the marker the heir sees the touch: the holder lives, and the heir
/// gives way.
fn heir_gives_way_to_a_touch_after_its_watch() -> Result<(), String> {
    let dir = Arc::new(Scratch::new());
    let w = World::new();
    let p = process(&w, who_ns2(4103));
    let (held, lost) = open_with(&p, &dir).map_err(|e| format!("the holder: {e}"))?;
    let asleep = p.pause(&[Op::ReadSmall], "lock");
    check!(asleep.arrived(), "the holder's lease thread never came to its touch");
    let h = process(&w, who(ME));
    let marker = h.pause(&[Op::CreateNew], "takeover*");
    let (h2, d2) = (Arc::clone(&h), Arc::clone(&dir));
    let heir = thread::spawn(move || open(&h2, &d2));
    check!(marker.arrived(), "the heir never came to its marker");
    let before = touched(&dir.join("lock"));
    asleep.go();
    let until = std::time::Instant::now() + Duration::from_secs(2);
    while touched(&dir.join("lock")) == before {
        check!(std::time::Instant::now() < until, "the holder never touched its lock");
        thread::sleep(Duration::from_millis(1));
    }
    marker.go();
    let heir = joined(heir, "the heir")?;
    check!(held_off(&heir), "the heir of a holder that touches: {}", shown(&heir));
    check!(lost_of(&lost).is_none(), "the holder lost its lease");
    check!(lock_now(&dir) == held.life.lease().record_line(), "the lock changed");
    Ok(())
}

/// `.5`: a marker left by an earlier boot whose touch lies ahead of this
/// boot's clock, which stepped back, is stale: no process holds its file,
/// and nothing touches a marker, so no wait would tell more.
fn marker_touched_ahead_of_the_clock_is_moved() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    let before = Who { boot: "boot-0".into(), ..who(ME) };
    plant(&dir, "lock", &lock_line(&before, 3), OLD);
    plant(&dir, "takeover", &marker_line(&before, 4), OLD);
    let ahead = SystemTime::now() + OLD;
    fs::File::options().write(true).open(dir.join("takeover")).unwrap().set_modified(ahead).unwrap();
    let a = process(&w, who(ME));
    let r = open(&a, &dir);
    check!(r.is_ok(), "not taken: {}", shown(&r));
    check!(!dir.join("takeover").exists(), "a marker is left");
    Ok(())
}

/// `.12`: a holder judged by its lease stops touching (it paused); an heir
/// judges it stale, claims the marker, looks again and pauses before it
/// removes the lock. The holder wakes and releases, and a new starter
/// comes. The release must not make way for the starter, whose lock the
/// heir would then remove: it leaves the lock, one process holds, and the
/// lock is its.
fn release_during_a_takeover_leaves_the_lock() -> Result<(), String> {
    let dir = Arc::new(Scratch::new());
    let w = World::new();
    let p = process(&w, who_ns2(4103));
    let held = open(&p, &dir).map_err(|e| format!("the holder: {e}"))?;
    let pp = p.pause(&[Op::ReadSmall], "lock");
    check!(pp.arrived(), "the holder's lease thread never came to its touch");
    let h = process(&w, who(ME));
    let ph = h.pause(&[Op::RemoveFile], "lock");
    let (h2, d2) = (Arc::clone(&h), Arc::clone(&dir));
    let heir = thread::spawn(move || open(&h2, &d2));
    check!(ph.arrived(), "the heir never came to its removal of the lock");
    let releaser = thread::spawn(move || held.life.release());
    pp.go();
    let released = joined(releaser, "the release")?.map_err(|e| format!("the release: {e}"))?;
    let n = process(&w, who(OTHER));
    let starter = open(&n, &dir);
    ph.go();
    let heir = joined(heir, "the heir")?;
    check!(!released, "the release removed the lock under the heir's marker");
    check!(heir.is_ok() != starter.is_ok(), "heir: {}; starter: {}", shown(&heir), shown(&starter));
    let holder = heir.as_ref().or(starter.as_ref()).map_err(|_| "no holder".to_string())?;
    check!(lock_now(&dir) == holder.life.lease().record_line(), "the lock is not the holder's");
    Ok(())
}

// ---- release and the lease thread ----

/// `.12`: a release removes its own record.
fn release_removes_its_own_record() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    let a = process(&w, who(ME));
    let o = open(&a, &dir).map_err(|e| format!("not taken: {e}"))?;
    let gone = o.life.release().map_err(|e| format!("release: {e}"))?;
    check!(gone && !dir.join("lock").exists(), "the lock is left");
    let o = open(&a, &dir).map_err(|e| format!("not taken again: {e}"))?;
    check!(o.life.epoch() == 2, "epoch {}", o.life.epoch());
    Ok(())
}

/// Replaces `lock` with another process's record, as a takeover would.
fn take_over_by_hand(dir: &Scratch, l: &str) {
    fs::write(dir.join("lock.side"), l).unwrap();
    touch_ago(&dir.join("lock.side"), OLD);
    fs::rename(dir.join("lock.side"), dir.join("lock")).unwrap();
}

/// `.12`: a release removes only its own record: one that another process
/// took over stays.
fn release_leaves_a_record_not_its_own() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    let a = process(&w, who(ME));
    let o = open(&a, &dir).map_err(|e| format!("not taken: {e}"))?;
    let other = lock_line(&who(OTHER), 2);
    take_over_by_hand(&dir, &other);
    let gone = o.life.release().map_err(|e| format!("release: {e}"))?;
    check!(!gone && lock_now(&dir) == other, "the other's record went: {:?}", lock_now(&dir));
    Ok(())
}

/// The modified time of a file, as nanoseconds since 1970.
fn touched(path: &Path) -> u128 {
    let t = fs::metadata(path).and_then(|m| m.modified()).unwrap();
    t.duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
}

/// `.7`: the lease thread touches the lock on its own.
fn lease_thread_keeps_touching() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    let a = process(&w, who(ME));
    let (o, lost) = open_with(&a, &dir).map_err(|e| format!("not taken: {e}"))?;
    touch_ago(&dir.join("lock"), OLD);
    let before = touched(&dir.join("lock"));
    thread::sleep(Duration::from_millis(100));
    check!(touched(&dir.join("lock")) > before, "no touch in 100 ms");
    check!(lost_of(&lost).is_none(), "the lease was lost");
    drop(o);
    Ok(())
}

/// `.8`: the lease thread touches only its own record; when the lock holds
/// another's, the process is told it lost the dir, and the other record is
/// not touched.
fn lease_thread_stops_on_a_foreign_record() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    let a = process(&w, who(ME));
    let (o, lost) = open_with(&a, &dir).map_err(|e| format!("not taken: {e}"))?;
    take_over_by_hand(&dir, &lock_line(&who(OTHER), 2));
    let before = touched(&dir.join("lock"));
    thread::sleep(Duration::from_millis(150));
    let r = lost_of(&lost);
    check!(r.as_ref().is_some_and(|r| r.name == "dir-held" && r.code == 122), "not told: {r:?}");
    check!(touched(&dir.join("lock")) == before, "the other's record was touched");
    drop(o);
    Ok(())
}

/// `.8`: a lock removed by hand leaves the holder no record of its own:
/// the process is told it lost the dir.
fn lease_thread_stops_when_the_lock_is_gone() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    let a = process(&w, who(ME));
    let (o, lost) = open_with(&a, &dir).map_err(|e| format!("not taken: {e}"))?;
    fs::remove_file(dir.join("lock")).unwrap();
    thread::sleep(Duration::from_millis(150));
    let r = lost_of(&lost);
    check!(r.as_ref().is_some_and(|r| r.name == "dir-held" && r.code == 122), "not told: {r:?}");
    drop(o);
    Ok(())
}

// ---- epochs and folders ----

/// `.13`: the new epoch is one past every epoch the root names: its
/// starts' records, a side file, the lock.
fn epoch_is_one_past_every_name_and_record() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    earlier_start(&dir, word(2), 2, M3, &[]);
    earlier_start(&dir, W3, 7, M3, &[]);
    plant(&dir, "lock.5.999.0", "", OLD);
    plant(&dir, "lock", &lock_line(&who(4100), 4), OLD);
    let a = process(&w, who(ME));
    let o = open(&a, &dir).map_err(|e| format!("not taken: {e}"))?;
    check!(o.life.epoch() == 8, "epoch {}", o.life.epoch());
    check!(starts_of(&o) == [(2, word(2)), (7, W3)], "earlier starts {:?}", starts_of(&o));
    Ok(())
}

/// `.13`: a marker's epoch counts too. An heir at work holds the marker,
/// with epoch 9, and has removed the lock it took over; a starter that
/// finds no lock takes epoch 10.
fn epoch_is_one_past_a_markers_claim() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    let _heir = process(&w, who(4103));
    plant(&dir, "takeover", &marker_line(&who(4103), 9), NOW);
    let a = process(&w, who(ME));
    let o = open(&a, &dir).map_err(|e| format!("not taken: {e}"))?;
    check!(o.life.epoch() == 10, "epoch {}", o.life.epoch());
    Ok(())
}

/// `.13`: a start names its epoch and pauses before it links its lock.
/// Another start opens the root meanwhile, writes a segment and ends, by
/// `end`. The start that wakes must take a higher epoch than that one had,
/// and be handed its files: with a lower one boot would end them where its
/// own begin, and every row and vote of that start would be forgotten.
/// Paused before its side file, whose name counts too, it has the very epoch
/// that start takes.
fn paused_before_its_link(end: fn(&World, Opened) -> Result<(), String>) -> Result<(), String> {
    for (op, name) in [(Op::HardLink, "lock"), (Op::CreateNew, "lock.*")] {
        paused_before(op, name, end).map_err(|e| format!("paused at {op:?}: {e}"))?;
    }
    Ok(())
}

/// One such pause, at the start's call `op` on `name`.
fn paused_before(op: Op, name: &str, end: fn(&World, Opened) -> Result<(), String>) -> Result<(), String> {
    let dir = Arc::new(Scratch::new());
    let w = World::new();
    let a = process(&w, who(ME));
    let link = a.pause(&[op], name);
    let (a2, d2) = (Arc::clone(&a), Arc::clone(&dir));
    let first = thread::spawn(move || open(&a2, &d2));
    check!(link.arrived(), "the first start never came to its pause");
    let b = process(&w, who(OTHER));
    let o = open(&b, &dir).map_err(|e| format!("the second start: {e}"))?;
    let (epoch, member, seg) = (o.life.epoch(), o.life.member(), named(o.life.word(), "1"));
    drop(o.life.create(&seg).map_err(|e| format!("{e}"))?);
    grow(&o.life.folder().join(&seg), 100);
    end(&w, o)?;
    link.go();
    let o = joined(first, "the first start")?.map_err(|e| format!("the first start: {e}"))?;
    let mine = o.life.epoch();
    check!(mine > epoch, "it took epoch {mine} after a start of epoch {epoch}, and was given {:?}", starts_of(&o));
    let n = read_in(&o, epoch, &seg, 0)?;
    check!(n == 100 && o.life.member() == member, "it read {n} of 100 of the start before it");
    Ok(())
}

fn a_paused_start_takes_no_epoch_behind_a_life_that_ended() -> Result<(), String> {
    paused_before_its_link(|_, o| o.life.release().map(|_| ()).map_err(|e| format!("release: {e}")))
}

fn a_paused_heir_takes_no_epoch_behind_a_life_that_died() -> Result<(), String> {
    paused_before_its_link(|w, o| {
        w.kill(OTHER);
        drop(o);
        Ok(())
    })
}

/// `.13`: the start that came meanwhile stopped before it made `data/`. A
/// holder judged by its lease may wake there and write its record: its
/// epoch stays below the heir's, so a later boot ends its lines where the
/// heir's begin.
fn a_paused_heir_takes_no_epoch_behind_the_lock_it_takes() -> Result<(), String> {
    let dir = Arc::new(Scratch::new());
    let w = World::new();
    let a = process(&w, who(ME));
    let link = a.pause(&[Op::HardLink], "lock");
    let (a2, d2) = (Arc::clone(&a), Arc::clone(&dir));
    let heir = thread::spawn(move || open(&a2, &d2));
    check!(link.arrived(), "the start never came to its link");
    let b = process(&w, who_ns2(4103));
    let after = b.pause(&[Op::CreateDir], "data");
    let (b2, d3) = (Arc::clone(&b), Arc::clone(&dir));
    let holder = thread::spawn(move || open(&b2, &d3));
    check!(after.arrived(), "the second start never came to its data/");
    let epoch = lock_epoch(&dir)?;
    b.quiet_touches();
    link.go();
    let o = joined(heir, "the heir")?.map_err(|e| format!("the heir: {e}"))?;
    let mine = o.life.epoch();
    after.go();
    let _ = joined(holder, "the second start")?;
    check!(mine > epoch, "it took epoch {mine} after a lock of epoch {epoch}");
    check!(
        record_of(&dir, &o).contains(&format!(" epoch={mine} ")),
        "the heir's record holds {:?}",
        record_of(&dir, &o)
    );
    Ok(())
}

/// The epoch `lock` carries now.
fn lock_epoch(dir: &Scratch) -> Result<u64, String> {
    let line = lock_now(dir);
    let k = line.split(" epoch=").nth(1).and_then(|r| r.split(' ').next()?.parse().ok());
    k.ok_or_else(|| format!("the lock holds {line:?}"))
}

/// SHELL 2.4: an open that fails lets the lock go. Each disk call of an
/// open of an empty root, and of a takeover, fails once in turn, with the
/// process living on: the next open must take the root, not find it held
/// by the very process that failed, and must be given the earlier start.
fn a_failed_open_leaves_the_dir_free() -> Result<(), String> {
    let me = ::io::lease::Me::read(&RealDisk).map_err(|e| format!("me: {e}"))?;
    let gone = Who { pid: 4_194_311, start: 1, boot: me.boot, ns: me.ns, host: Some(me.host) };
    let mut left = Vec::new();
    for heir in [false, true] {
        for n in 0.. {
            let dir = Scratch::new();
            if heir {
                earlier_start(&dir, W3, 3, M3, &[(1, 100)]);
                plant(&dir, "lock", &lock_line(&gone, 3), OLD);
                plant(&dir, "takeover", &marker_line(&gone, 4), OLD);
            }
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
            let next = dir::open(Arc::new(RealDisk), dir.path(), &opts(), super::hook().0);
            match &next {
                Err(e) => left.push(format!("heir {heir}, call {n}, {failed}: {e}")),
                Ok(o) if heir => {
                    let read = read_in(o, 3, &named(W3, "1"), 0)?;
                    check!(read == 100 && o.life.member() == M3, "heir, call {n}, {failed}: read {read} of 100");
                }
                Ok(_) => {}
            }
        }
    }
    check!(left.is_empty(), "{} failed calls leave the dir held, the first: {}", left.len(), left[0]);
    Ok(())
}

/// `.14`: a start makes only names that carry its word.
fn only_own_word_names_are_made() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    let a = process(&w, who(ME));
    let o = open(&a, &dir).map_err(|e| format!("not taken: {e}"))?;
    check!(o.life.create(&named(o.life.word(), "1")).is_ok(), "its own name refused");
    let other = named(o.life.word() ^ 1, "1");
    let r = o.life.create(&other);
    check!(r.as_ref().is_err_and(|e| e.kind() == std::io::ErrorKind::InvalidInput), "another word's name: {r:?}");
    check!(!o.life.folder().join(&other).exists(), "another word's file made");
    Ok(())
}

/// `dir-lease.19`: a root whose `project` names another project is refused
/// at its open, naming both, before it makes anything of its own.
fn a_root_of_another_project_is_refused_naming_both() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    fs::write(dir.join("project"), "6661726d\n").unwrap();
    plant(&dir, "lock", &lock_line(&who(4100), 3), OLD);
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
/// project is refused, naming both, before its lock: nothing in it is
/// taken, renamed or written, so every file of it, the other project's
/// start and lock among them, is as it was, byte for byte.
fn a_root_of_another_project_is_left_as_it_was() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    earlier_start(&dir, W3, 3, M3, &[(1, 100)]);
    fs::write(dir.join("project"), "6661726d\n").unwrap();
    plant(&dir, "lock", &lock_line(&who(4100), 3), OLD);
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
/// `dir-version`, naming a file of it, before its lock: nothing in it is
/// read past that name, taken or written.
fn a_root_of_the_older_tree_is_refused_and_left_as_it_was() -> Result<(), String> {
    for folder in ["e3", "retired-3"] {
        let dir = Scratch::new();
        let w = World::new();
        fs::create_dir(dir.join(folder)).unwrap();
        fs::write(dir.join(folder).join("journal-3-1"), vec![0xab; 100]).unwrap();
        fs::write(dir.join("project"), "73686f70\n").unwrap();
        plant(&dir, "lock", &lock_line(&who(4100), 3), OLD);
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
    let id = o.life.member();
    o.life.release().map_err(|e| format!("release: {e}"))?;
    let (o, _) = open_as(&a, &dir, "127.0.0.1:4999").map_err(|e| format!("not taken at the new address: {e}"))?;
    check!(o.life.member() == id, "the root's id moved: {:?} became {:?}", id, o.life.member());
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
    let project = dir.join("project");
    let flushed = log.iter().position(|c| c.op == Op::SyncAll && c.path == project);
    let named =
        flushed.and_then(|f| log[f..].iter().position(|c| c.op == Op::SyncDir && c.path == dir.path()).map(|k| f + k));
    let side = o.life.folder().join(format!("{:016x}.new", o.life.word()));
    let wrote = log.iter().position(|c| c.op == Op::WriteAllAt && c.path == side);
    check!(
        flushed.is_some() && named.is_some() && wrote > named,
        "project flushed at {flushed:?}, the root at {named:?}, the record written at {wrote:?}"
    );
    Ok(())
}

/// spec/DISK.md 2.2: the start's record goes whole: written to a side name,
/// flushed, renamed onto `#log/<word>` and `log/` flushed, before any other
/// file of the start is made.
fn the_record_is_whole_and_flushed_before_any_other_file() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    let a = process(&w, who(ME));
    let o = open(&a, &dir).map_err(|e| format!("not taken: {e}"))?;
    drop(o.life.create(&named(o.life.word(), "1")).map_err(|e| format!("{e}"))?);
    let folder = o.life.folder();
    let side = folder.join(format!("{:016x}.new", o.life.word()));
    let log = a.log();
    let at = |op: Op, path: &Path| log.iter().position(|c| c.op == op && c.path == path);
    let wrote = at(Op::WriteAllAt, &side);
    let flushed = at(Op::SyncAll, &side);
    let renamed = at(Op::Rename, &side);
    let named =
        renamed.and_then(|r| log[r..].iter().position(|c| c.op == Op::SyncDir && c.path == folder).map(|k| r + k));
    let other = log.iter().position(|c| c.op == Op::CreateNew && c.path.starts_with(folder) && c.path != side);
    check!(
        wrote.is_some() && flushed > wrote && renamed > flushed && named > renamed && other > named,
        "written {wrote:?}, flushed {flushed:?}, renamed {renamed:?}, log/ flushed {named:?}, another file {other:?}"
    );
    check!(
        !side.exists() && record_of(&dir, &o).starts_with("fero-lock 1 pid=4101 "),
        "the record {:?}",
        record_of(&dir, &o)
    );
    Ok(())
}

/// spec/DISK.md 2.2: the lease thread touches the start's record with the
/// lock.
fn the_record_is_touched_with_the_lock() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    let a = process(&w, who(ME));
    let o = open(&a, &dir).map_err(|e| format!("not taken: {e}"))?;
    let record = o.life.folder().join(format!("{:016x}", o.life.word()));
    touch_ago(&record, OLD);
    let before = touched(&record);
    thread::sleep(Duration::from_millis(100));
    check!(touched(&record) > before, "no touch of the record in 100 ms");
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
        o.life.member() == made && kept == made,
        "the start took {:?}, data/#id holds {kept:?}, made {made:?}",
        o.life.member()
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
    check!(!dir.join("lock").exists(), "the lock was left");
    Ok(())
}

/// spec/DISK.md 2.12: a root on a network file system is refused `config`
/// before its lock, naming the folder and the kind; nothing is made.
fn a_network_file_system_is_refused_before_the_lock() -> Result<(), String> {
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
        check!(!dir.join("lock").exists() && !dir.join("data").exists(), "{kind}: the open made a file");
    }
    Ok(())
}

/// spec/DISK.md 2.2: a start with no record is gone. Its files are no
/// earlier start's to read, and its record's epoch counts for nothing.
fn a_start_with_no_record_is_gone() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    earlier_start(&dir, W3, 3, M3, &[(1, 100)]);
    fs::remove_file(log_of(dir.path()).join(format!("{W3:016x}"))).unwrap();
    let a = process(&w, who(ME));
    let o = open(&a, &dir).map_err(|e| format!("not taken: {e}"))?;
    check!(starts_of(&o).is_empty(), "earlier starts {:?}", starts_of(&o));
    check!(o.life.epoch() == 1, "epoch {}", o.life.epoch());
    Ok(())
}

/// Reads a file of the first earlier start from `at`, into a buffer of 256
/// bytes.
fn read_from(o: &Opened, name: &str, at: u64) -> Result<usize, String> {
    let r = o.retired.first().ok_or("no earlier start")?;
    let f = r.open(name).map_err(|e| format!("{name}: {e}"))?;
    r.read_at(&f, at, &mut [0u8; 256]).map_err(|e| format!("{name}: {e}"))
}

/// `.17`: an earlier start's files are never read past the sizes the open
/// took once: not past a segment's size then, and not in a segment made
/// after.
fn earlier_reads_stop_at_the_sizes_taken_once() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    earlier_start(&dir, W3, 3, M3, &[(1, 100), (50, 70)]);
    stale_lock(&dir);
    let a = process(&w, who(ME));
    let o = open(&a, &dir).map_err(|e| format!("not taken: {e}"))?;
    // The old holder, paused and woken, writes on after the open.
    grow(&log_of(dir.path()).join(named(W3, "50")), 30);
    fs::write(log_of(dir.path()).join(named(W3, "90")), [0xcd; 20]).unwrap();
    check!(read_from(&o, &named(W3, "1"), 0)? == 100, "the first segment");
    let n = read_from(&o, &named(W3, "50"), 0)?;
    check!(n == 70, "read {n} of the last segment, past its 70");
    check!(read_from(&o, &named(W3, "50"), 70)? == 0, "read past the size at the open");
    check!(read_from(&o, &named(W3, "90"), 0)? == 0, "read a segment made after the open");
    check!(read_from(&o, &format!("{W3:016x}"), 0)? > 0, "the record does not read");
    Ok(())
}

/// `.17`: two earlier starts, each read to the sizes at the open, in
/// epoch order.
fn two_earlier_starts_are_each_read_to_their_sizes() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    earlier_start(&dir, word(5), 5, M3, &[(1, 80)]);
    earlier_start(&dir, word(4), 4, M3, &[(1, 100)]);
    plant(&dir, "lock", &lock_line(&who(4100), 5), OLD);
    let a = process(&w, who(ME));
    let o = open(&a, &dir).map_err(|e| format!("not taken: {e}"))?;
    check!(starts_of(&o) == [(4, word(4)), (5, word(5))], "earlier starts {:?}", starts_of(&o));
    grow(&log_of(dir.path()).join(named(word(4), "1")), 30);
    grow(&log_of(dir.path()).join(named(word(5), "1")), 30);
    let (four, five) = (read_in(&o, 4, &named(word(4), "1"), 0)?, read_in(&o, 5, &named(word(5), "1"), 0)?);
    check!(four == 100 && five == 80, "read {four} of 100 and {five} of 80");
    Ok(())
}

/// Reads the file `name` of the earlier start of epoch `k` from `at`, into
/// a buffer of 256 bytes.
fn read_in(o: &Opened, k: u64, name: &str, at: u64) -> Result<usize, String> {
    let r = o.retired.iter().find(|r| r.epoch() == k).ok_or(format!("no earlier start {k}"))?;
    let f = r.open(name).map_err(|e| format!("{name}: {e}"))?;
    r.read_at(&f, at, &mut [0u8; 256]).map_err(|e| format!("{name}: {e}"))
}

/// Appends `n` bytes to a file, as a paused holder that woke would.
fn grow(path: &Path, n: usize) {
    let mut f = fs::OpenOptions::new().append(true).open(path).unwrap();
    std::io::Write::write_all(&mut f, &vec![0xcd; n]).unwrap();
}

/// An earlier start opens only its own files: a name with a `/` in it and a
/// name of another word are refused before the disk is touched, so no read
/// reaches past the folder or a file its limits do not name.
fn an_earlier_start_opens_only_its_own_names() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    earlier_start(&dir, W3, 3, M3, &[(1, 100)]);
    fs::write(log_of(dir.path()).join(named(word(2), "1")), [0xcd; 50]).unwrap();
    fs::write(dir.join("data").join("x-3"), [0xcd; 50]).unwrap();
    plant(&dir, "lock", &lock_line(&who(4100), 3), OLD);
    let a = process(&w, who(ME));
    let o = open(&a, &dir).map_err(|e| format!("not taken: {e}"))?;
    let r = o.retired.first().ok_or("no earlier start")?;
    let own = named(W3, "1");
    for name in ["../x-3".to_string(), named(word(2), "1"), format!("{own}/")] {
        let before = a.log().len();
        let e = r.open(&name).err().ok_or(format!("{name} opened"))?;
        check!(e.kind() == std::io::ErrorKind::InvalidInput, "{name}: {e}");
        check!(a.log().len() == before, "{name}: the disk was touched");
    }
    check!(r.open(&own).is_ok(), "its own segment refused");
    Ok(())
}

/// `.18`: a roll makes a new file and unlinks the old: a reader of the old
/// file reads it whole.
fn roll_leaves_a_reader_whole() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    let a = process(&w, who(ME));
    let o = open(&a, &dir).map_err(|e| format!("not taken: {e}"))?;
    let (one, two) = (named(o.life.word(), "x-1"), named(o.life.word(), "x-2"));
    drop(o.life.create(&one).map_err(|e| format!("{e}"))?);
    let old = o.life.folder().join(&one);
    fs::write(&old, [7u8; 100]).unwrap();
    let mut reader = fs::File::open(&old).unwrap();
    o.life.roll(&one, &two, 40).map_err(|e| format!("roll: {e}"))?;
    let mut all = Vec::new();
    reader.read_to_end(&mut all).unwrap();
    check!(all.len() == 100, "the reader read {} of 100", all.len());
    let new = fs::read(o.life.folder().join(&two)).unwrap_or_default();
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
    let (one, two) = (named(o.life.word(), "x-1"), named(o.life.word(), "x-2"));
    a.cut_after(Op::RemoveFile, &one, Keep::Removals);
    let h = o.life.create(&one).map_err(|e| format!("{e}"))?;
    let made =
        a.write_all_at(&h, 0, &[7u8; 100]).and_then(|()| a.sync_data(&h)).and_then(|()| a.sync_dir(o.life.folder()));
    made.map_err(|e| format!("{one}: {e}"))?;
    let r = o.life.roll(&one, &two, 40);
    check!(r.is_err(), "the roll ran past the cut");
    let (old, new) = (o.life.folder().join(&one), o.life.folder().join(&two));
    let (old, new) = (fs::read(old).unwrap_or_default(), fs::read(new).unwrap_or_default());
    check!(
        new == [7u8; 40] || old == [7u8; 100],
        "both lost: the old holds {} bytes, the new {}",
        old.len(),
        new.len()
    );
    Ok(())
}
