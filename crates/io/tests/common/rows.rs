//! The rows of the lease table (spec/SHELL.md 5.3): lock states (none,
//! live, stale by pid, stale by lease, another machine's, a marker held, a
//! marker stale) against what a starting process does, and an open's steps
//! after the lock. Each row is a dir on a real temporary folder, and one or
//! more processes, each a `FaultDisk` with its own planted identity.

use std::fs;
use std::io::Read;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use ::io::dir::Opened;
use ::io::disk::{Disk, Hooked, RealDisk};
use wire::boot;

use super::fault::{Keep, Op, Who, World};
use super::*;
use crate::check;

/// Every row, by name.
pub const ROWS: &[(&str, Row)] = &[
    ("empty_dir_takes_epoch_1_and_draws_a_member", empty_dir_takes_epoch_1_and_draws_a_member),
    ("a_dir_of_another_project_is_refused_naming_both", a_dir_of_another_project_is_refused_naming_both),
    ("a_dir_of_another_project_is_left_as_it_was", a_dir_of_another_project_is_left_as_it_was),
    ("a_dir_of_another_address_is_refused", a_dir_of_another_address_is_refused),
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
    ("epoch_is_one_past_every_name", epoch_is_one_past_every_name),
    ("epoch_is_one_past_a_markers_claim", epoch_is_one_past_a_markers_claim),
    ("a_paused_start_takes_no_epoch_behind_a_life_that_ended", a_paused_start_takes_no_epoch_behind_a_life_that_ended),
    ("a_paused_heir_takes_no_epoch_behind_a_life_that_died", a_paused_heir_takes_no_epoch_behind_a_life_that_died),
    ("a_paused_heir_takes_no_epoch_behind_the_lock_it_takes", a_paused_heir_takes_no_epoch_behind_the_lock_it_takes),
    ("a_failed_open_leaves_the_dir_free", a_failed_open_leaves_the_dir_free),
    ("only_own_epoch_names_are_made", only_own_epoch_names_are_made),
    ("old_folder_is_renamed_before_any_read", old_folder_is_renamed_before_any_read),
    ("rename_is_on_disk_before_the_folder_is_read", rename_is_on_disk_before_the_folder_is_read),
    ("boot_record_is_flushed_before_the_folder_is_read", boot_record_is_flushed_before_the_folder_is_read),
    ("boot_record_names_the_folder_its_bound_and_the_member", boot_record_names_the_folder_its_bound_and_the_member),
    ("member_from_a_segment_when_no_boot_record_reads", member_from_a_segment_when_no_boot_record_reads),
    ("member_comes_from_the_newest_boot_record", member_comes_from_the_newest_boot_record),
    ("retired_reads_stop_at_the_bound", retired_reads_stop_at_the_bound),
    ("retired_open_refuses_other_names", retired_open_refuses_other_names),
    ("bound_is_shared_in_chain_order", bound_is_shared_in_chain_order),
    ("older_folders_keep_the_bound_their_boot_record_names", older_folders_keep_the_bound_their_boot_record_names),
    ("unnamed_folder_is_bounded_at_the_open", unnamed_folder_is_bounded_at_the_open),
    ("two_live_folders_are_both_bounded", two_live_folders_are_both_bounded),
    ("torn_boot_record_leaves_its_folder_bounded", torn_boot_record_leaves_its_folder_bounded),
    ("zombie_extending_a_segment_moves_no_share", zombie_extending_a_segment_moves_no_share),
    ("roll_leaves_a_reader_whole", roll_leaves_a_reader_whole),
    ("roll_survives_a_power_cut", roll_survives_a_power_cut),
];

const ME: u32 = 4101;
const OTHER: u32 = 4102;
const M3: [u8; 16] = [3; 16];

/// The retired folders an open gave, as (epoch, bound).
fn retired_of(o: &Opened) -> Vec<(u64, Option<u64>)> {
    o.retired.iter().map(|r| (r.epoch(), r.bound())).collect()
}

/// The boot record this life wrote.
fn boot_of(o: &Opened) -> Result<(u64, u64, u64, [u8; 16], String), String> {
    let e = o.life.epoch();
    let bytes = fs::read(o.life.folder().join(format!("boot-{e}"))).map_err(|x| format!("boot-{e}: {x}"))?;
    let b = boot::read(&bytes).map_err(|x| format!("boot-{e} does not read: {x:?}"))?;
    // Field 4, the peer id made from the member name and the disk id
    // (SHAPES 2, 6.2).
    let peer = kernel::members::peer_id(&NAME, &b.header.member);
    check!(b.header.epoch == e && b.project == "shop" && b.peer == peer, "boot-{e} holds {b:?}");
    Ok((b.retired, b.end, b.header.epoch, b.header.member, b.project.to_string()))
}

/// A stale lock: process 4100 of this namespace, not running, untouched
/// for an hour, at epoch 3.
fn stale_lock(dir: &Scratch) -> String {
    let l = lock_line(&who(4100), 3);
    plant(dir, "lock", &l, OLD);
    l
}

// ---- none ----

/// An empty dir: the lock is taken at epoch 1, `e1/boot-1` names no
/// retired folder, and a member id is drawn.
fn empty_dir_takes_epoch_1_and_draws_a_member() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    let a = process(&w, who(ME));
    let o = open(&a, &dir).map_err(|e| format!("not taken: {e}"))?;
    check!(o.life.epoch() == 1, "epoch {}", o.life.epoch());
    check!(lock_now(&dir) == o.life.lease().record_line(), "the lock holds {:?}", lock_now(&dir));
    let (retired, end, _, member, _) = boot_of(&o)?;
    check!(retired == 0 && end == 0, "boot-1 names {retired} and {end}");
    check!(member == o.life.member() && member != [0; 16], "member {member:?}");
    check!(o.retired.is_empty(), "retired {:?}", retired_of(&o));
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

/// `.2`: a live holder refuses the start before it reads anything of the
/// dir's folders.
fn live_holder_refuses_before_any_read() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    life_folder(&dir, "e3", 3, M3, &[(1, 100)]);
    let _holder = process(&w, who(OTHER));
    plant(&dir, "lock", &lock_line(&who(OTHER), 3), NOW);
    let a = process(&w, who(ME));
    let r = open(&a, &dir);
    check!(held_off(&r), "not refused dir-held: {}", shown(&r));
    let read = a.log().into_iter().find(|c| c.path.starts_with(dir.join("e3")));
    check!(read.is_none(), "read the folder before the lock: {read:?}");
    check!(dir.join("e3").is_dir(), "e3 moved");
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
    life_folder(&dir, "e3", 3, M3, &[]);
    plant(&dir, "lock", &lock_line(&who(OTHER), 3), NOW);
    let a = process(&w, who(ME));
    let d: Arc<dyn Disk> = Arc::clone(&a) as Arc<dyn Disk>;
    let t0 = std::time::Instant::now();
    let o = dir::open(d, dir.path(), &Opts { dials: Dials::SHELL, ..opts() }, hook().0);
    let took = t0.elapsed();
    let o = o.map_err(|e| format!("not taken: {e}"))?;
    check!(took < Duration::from_nanos(Dials::SHELL.touch_ns / 4), "taken after {took:?}");
    check!(o.life.epoch() == 4, "epoch {}", o.life.epoch());
    check!(retired_of(&o) == [(3, Some(0))], "retired {:?}", retired_of(&o));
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

/// `.13`: the new epoch is one past every epoch the dir names.
fn epoch_is_one_past_every_name() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    fs::create_dir(dir.join("retired-2")).unwrap();
    life_folder(&dir, "e3", 3, M3, &[]);
    plant(&dir, "lock.5.999.0", "", OLD);
    plant(&dir, "lock", &lock_line(&who(4100), 4), OLD);
    let a = process(&w, who(ME));
    let o = open(&a, &dir).map_err(|e| format!("not taken: {e}"))?;
    check!(o.life.epoch() == 6, "epoch {}", o.life.epoch());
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

/// `.13`, `.15`: a start names its epoch and pauses before it links its
/// lock. Another life opens the dir meanwhile, writes a segment and ends,
/// by `end`. The start that wakes must take a higher epoch than that life
/// had, and be handed its folder: with a lower one it would neither rename
/// nor read it, and every row and vote of that life would be forgotten.
/// Paused before its side file, whose name counts too, it has the very epoch
/// that life takes.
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
    let (epoch, member) = (o.life.epoch(), o.life.member());
    drop(o.life.create(&format!("journal-{epoch}-1")).map_err(|e| format!("{e}"))?);
    grow(&o.life.folder().join(format!("journal-{epoch}-1")), 100);
    end(&w, o)?;
    link.go();
    let o = joined(first, "the first start")?.map_err(|e| format!("the first start: {e}"))?;
    let mine = o.life.epoch();
    check!(mine > epoch, "it took epoch {mine} after a life of epoch {epoch}, and was given {:?}", retired_of(&o));
    let n = read_in(&o, epoch, &format!("journal-{epoch}-1"), 0)?;
    check!(n == 100 && o.life.member() == member, "it read {n} of 100 of the life before it");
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

/// `.13`: the life that came meanwhile stopped before it made its folder.
/// A holder judged by its lease may wake there, and it renames each live
/// folder of a lower epoch than its own: the heir's, if the heir took one.
fn a_paused_heir_takes_no_epoch_behind_the_lock_it_takes() -> Result<(), String> {
    let dir = Arc::new(Scratch::new());
    let w = World::new();
    let a = process(&w, who(ME));
    let link = a.pause(&[Op::HardLink], "lock");
    let (a2, d2) = (Arc::clone(&a), Arc::clone(&dir));
    let heir = thread::spawn(move || open(&a2, &d2));
    check!(link.arrived(), "the start never came to its link");
    let b = process(&w, who_ns2(4103));
    let after = b.pause(&[Op::CreateDir], "e*");
    let (b2, d3) = (Arc::clone(&b), Arc::clone(&dir));
    let holder = thread::spawn(move || open(&b2, &d3));
    check!(after.arrived(), "the second start never came to its folder");
    let epoch = lock_epoch(&dir)?;
    b.quiet_touches();
    link.go();
    let o = joined(heir, "the heir")?.map_err(|e| format!("the heir: {e}"))?;
    let mine = o.life.epoch();
    after.go();
    let _ = joined(holder, "the second start")?;
    check!(mine > epoch, "it took epoch {mine} after a lock of epoch {epoch}");
    check!(o.life.folder().is_dir(), "the heir's folder was renamed");
    Ok(())
}

/// The epoch `lock` carries now.
fn lock_epoch(dir: &Scratch) -> Result<u64, String> {
    let line = lock_now(dir);
    let k = line.split(" epoch=").nth(1).and_then(|r| r.split(' ').next()?.parse().ok());
    k.ok_or_else(|| format!("the lock holds {line:?}"))
}

/// SHELL 2.4: an open that fails lets the lock go. Each disk call of an
/// open of an empty dir, and of a takeover, fails once in turn, with the
/// process living on: the next open must take the dir, not find it held by
/// the very process that failed, and must be given the old folder.
fn a_failed_open_leaves_the_dir_free() -> Result<(), String> {
    let me = ::io::lease::Me::read(&RealDisk).map_err(|e| format!("me: {e}"))?;
    let gone = Who { pid: 4_194_311, start: 1, boot: me.boot, ns: me.ns, host: Some(me.host) };
    let mut left = Vec::new();
    for heir in [false, true] {
        for n in 0.. {
            let dir = Scratch::new();
            if heir {
                life_folder(&dir, "e3", 3, M3, &[(1, 100)]);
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
                    let read = read_in(o, 3, "journal-3-1", 0)?;
                    check!(read == 100 && o.life.member() == M3, "heir, call {n}, {failed}: read {read} of 100");
                }
                Ok(_) => {}
            }
        }
    }
    check!(left.is_empty(), "{} failed calls leave the dir held, the first: {}", left.len(), left[0]);
    Ok(())
}

/// `.14`: a life makes only names of its own epoch.
fn only_own_epoch_names_are_made() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    let a = process(&w, who(ME));
    let o = open(&a, &dir).map_err(|e| format!("not taken: {e}"))?;
    check!(o.life.create("journal-1-1").is_ok(), "its own name refused");
    let r = o.life.create("journal-2-1");
    check!(r.as_ref().is_err_and(|e| e.kind() == std::io::ErrorKind::InvalidInput), "another epoch's name: {r:?}");
    check!(!o.life.folder().join("journal-2-1").exists(), "another epoch's file made");
    Ok(())
}

/// `.15`: the live folder is renamed to `retired-<k>` before anything in
/// it is read.
fn old_folder_is_renamed_before_any_read() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    life_folder(&dir, "e3", 3, M3, &[(1, 100)]);
    stale_lock(&dir);
    let a = process(&w, who(ME));
    let o = open(&a, &dir).map_err(|e| format!("not taken: {e}"))?;
    check!(dir.join("retired-3").is_dir() && !dir.join("e3").exists(), "e3 not renamed");
    check!(o.retired.first().is_some_and(|r| r.path() == dir.join("retired-3")), "retired {:?}", retired_of(&o));
    let log = a.log();
    let renamed = log.iter().position(|c| c.op == Op::Rename && c.path == dir.join("e3"));
    let read = log.iter().position(|c| {
        matches!(c.op, Op::OpenRead | Op::ReadSmall | Op::SizeOf)
            && (c.path.starts_with(dir.join("e3")) || c.path.starts_with(dir.join("retired-3")))
    });
    check!(
        renamed.is_some() && read.is_some_and(|r| Some(r) > renamed),
        "renamed at {renamed:?}, first read at {read:?}"
    );
    Ok(())
}

/// `.15`, `journal.11`: the rename of the old folder is flushed before
/// anything in it is read. The power goes just before the first read of
/// the renamed folder, losing every change of a name not flushed: the
/// rename is there.
fn rename_is_on_disk_before_the_folder_is_read() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    life_folder(&dir, "e3", 3, M3, &[(1, 100)]);
    stale_lock(&dir);
    let a = process(&w, who(ME));
    a.cut_at(Op::List, "retired-3", Keep::Nothing);
    let r = open(&a, &dir);
    check!(r.is_err(), "the open ran past the cut");
    check!(dir.join("retired-3").is_dir() && !dir.join("e3").exists(), "the rename was lost at the cut");
    Ok(())
}

/// `.16`: the boot record is written and flushed, with its folder and the
/// dir, before the retired folder is handed out.
fn boot_record_is_flushed_before_the_folder_is_read() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    life_folder(&dir, "e3", 3, M3, &[(1, 100)]);
    stale_lock(&dir);
    let a = process(&w, who(ME));
    let o = open(&a, &dir).map_err(|e| format!("not taken: {e}"))?;
    let boot = dir.join("e4").join("boot-4");
    let log = a.log();
    let wrote = log.iter().position(|c| c.op == Op::WriteAllAt && c.path == boot);
    let flushed = log.iter().position(|c| c.op == Op::SyncAll && c.path == boot);
    let folder = log.iter().rposition(|c| c.op == Op::SyncDir && c.path == dir.join("e4"));
    let root = log.iter().rposition(|c| c.op == Op::SyncDir && c.path == dir.path());
    check!(
        wrote.is_some() && flushed > wrote && folder > flushed && root > folder,
        "{wrote:?} {flushed:?} {folder:?} {root:?}"
    );
    let (retired, end, ..) = boot_of(&o)?;
    check!(retired == 3 && end == 100, "boot-4 names {retired} and {end}");
    Ok(())
}

/// The boot record names the renamed folder and its bound, the segments'
/// sizes summed, and carries the member id of the folder's boot record.
fn boot_record_names_the_folder_its_bound_and_the_member() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    life_folder(&dir, "e3", 3, M3, &[(1, 100), (50, 70)]);
    fs::write(dir.join("e3").join("tape-3-1"), [0u8; 10]).unwrap();
    stale_lock(&dir);
    let a = process(&w, who(ME));
    let o = open(&a, &dir).map_err(|e| format!("not taken: {e}"))?;
    let (retired, end, epoch, member, _) = boot_of(&o)?;
    check!((retired, end, epoch) == (3, 170, 4), "boot-4 names {retired}, {end}, epoch {epoch}");
    check!(member == M3 && o.life.member() == M3, "member {member:?}");
    check!(retired_of(&o) == [(3, Some(170))], "retired {:?}", retired_of(&o));
    Ok(())
}

/// With no boot record that reads, the member id comes from a segment's
/// header.
fn member_from_a_segment_when_no_boot_record_reads() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    let f = dir.join("e3");
    fs::create_dir(&f).unwrap();
    fs::write(f.join("boot-3"), b"").unwrap();
    let mut seg = Vec::new();
    wire::file::put_header(
        &mut seg,
        wire::journal::FILE_KIND,
        wire::journal::VERSION,
        &Header { epoch: 3, member: [5; 16] },
    );
    fs::write(f.join("journal-3-1"), seg).unwrap();
    stale_lock(&dir);
    let a = process(&w, who(ME));
    let o = open(&a, &dir).map_err(|e| format!("not taken: {e}"))?;
    check!(o.life.member() == [5; 16], "member {:?}", o.life.member());
    Ok(())
}

/// `dir-lease.19`: a dir whose newest boot record names another project is
/// refused at its open, naming both, before the open writes a boot record
/// of its own.
fn a_dir_of_another_project_is_refused_naming_both() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    let f = dir.join("e3");
    fs::create_dir_all(&f).unwrap();
    let mut b = Vec::new();
    put_boot(&mut b, &Boot { header: Header { epoch: 3, member: M3 }, project: "farm", retired: 0, end: 0, peer: 7 });
    fs::write(f.join("boot-3"), b).unwrap();
    plant(&dir, "lock", &lock_line(&who(4100), 3), OLD);
    let a = process(&w, who(ME));
    match open(&a, &dir) {
        Err(Error::Refused(r)) => {
            check!(r.name == "config" && r.why.contains("\"farm\"") && r.why.contains("\"shop\""), "refused {r:?}");
        }
        Err(e) => return Err(format!("refused, but not by name: {e}")),
        Ok(_) => return Err(String::from("the dir of another project was opened")),
    }
    check!(!dir.join("e4").exists(), "the open made its own folder");
    Ok(())
}

/// HEAL 2.4, "The config": a dir whose newest boot record names another
/// peer id than its disk id and this start's member name make, as when the
/// server's address moved, is refused `config` at its open before the open
/// writes a thing of its own, as one of another project is: its copies'
/// configs name the old peer, so none would stand.
fn a_dir_of_another_address_is_refused() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    let f = dir.join("e3");
    fs::create_dir_all(&f).unwrap();
    let mut b = Vec::new();
    let peer = kernel::members::peer_id(&[8; 16], &M3);
    put_boot(&mut b, &Boot { header: Header { epoch: 3, member: M3 }, project: "shop", retired: 0, end: 0, peer });
    fs::write(f.join("boot-3"), b).unwrap();
    plant(&dir, "lock", &lock_line(&who(4100), 3), OLD);
    let a = process(&w, who(ME));
    match open(&a, &dir) {
        Err(Error::Refused(r)) => check!(r.name == "config" && r.why.contains("another address"), "refused {r:?}"),
        Err(e) => return Err(format!("refused, but not by name: {e}")),
        Ok(_) => return Err(String::from("the dir of another address was opened")),
    }
    check!(!dir.join("e4").exists(), "the open made its own folder");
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

/// `dir-lease.19` (SHELL 2.4): a dir whose `project` names another
/// project is refused, naming both, before its lock: nothing in it is
/// taken, renamed or written, so every file of it, the other project's
/// live folder and lock among them, is as it was, byte for byte.
fn a_dir_of_another_project_is_left_as_it_was() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    let f = dir.join("e3");
    fs::create_dir_all(&f).unwrap();
    let mut b = Vec::new();
    put_boot(&mut b, &Boot { header: Header { epoch: 3, member: M3 }, project: "farm", retired: 0, end: 0, peer: 7 });
    fs::write(f.join("boot-3"), b).unwrap();
    fs::write(f.join("journal-3-1"), vec![0xab; 100]).unwrap();
    fs::write(dir.join("project"), "6661726d\n").unwrap();
    plant(&dir, "lock", &lock_line(&who(4100), 3), OLD);
    let before = files_of(dir.path());
    let a = process(&w, who(ME));
    match open(&a, &dir) {
        Err(Error::Refused(r)) => {
            check!(r.name == "config" && r.why.contains("\"farm\"") && r.why.contains("\"shop\""), "refused {r:?}");
        }
        Err(e) => return Err(format!("refused, but not by name: {e}")),
        Ok(_) => return Err(String::from("the dir of another project was opened")),
    }
    let after = files_of(dir.path());
    let names = |v: &[(String, Vec<u8>)]| v.iter().map(|(n, _)| n.clone()).collect::<Vec<_>>();
    check!(after == before, "the dir changed: {:?} became {:?}", names(&before), names(&after));
    Ok(())
}

/// `dir-lease.19`: a dir's first open writes `project`, the project's name
/// in hex on one line, and flushes it and the dir before the boot record.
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
    let boot = o.life.folder().join(format!("boot-{}", o.life.epoch()));
    let wrote = log.iter().position(|c| c.op == Op::WriteAllAt && c.path == boot);
    check!(
        flushed.is_some() && named.is_some() && wrote > named,
        "project flushed at {flushed:?}, the dir at {named:?}, the boot record written at {wrote:?}"
    );
    Ok(())
}

/// The member id comes from the newest retired folder's boot record that
/// reads, not the oldest's.
fn member_comes_from_the_newest_boot_record() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    life_folder(&dir, "retired-3", 3, M3, &[(1, 100)]);
    life_folder(&dir, "retired-4", 4, [4; 16], &[(101, 100)]);
    plant(&dir, "lock", &lock_line(&who(4100), 4), OLD);
    let a = process(&w, who(ME));
    let o = open(&a, &dir).map_err(|e| format!("not taken: {e}"))?;
    check!(o.life.member() == [4; 16], "member {:?}", o.life.member());
    Ok(())
}

/// Reads a retired file from `at`, into a buffer of 256 bytes.
fn read_from(o: &Opened, name: &str, at: u64) -> Result<usize, String> {
    let r = o.retired.first().ok_or("no retired folder")?;
    let f = r.open(name).map_err(|e| format!("{name}: {e}"))?;
    r.read_at(&f, at, &mut [0u8; 256]).map_err(|e| format!("{name}: {e}"))
}

/// `.17`: a retired folder is never read past its bound: not past a
/// segment's size at the rename, and not in a segment made after it.
fn retired_reads_stop_at_the_bound() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    life_folder(&dir, "e3", 3, M3, &[(1, 100), (50, 70)]);
    stale_lock(&dir);
    let a = process(&w, who(ME));
    let o = open(&a, &dir).map_err(|e| format!("not taken: {e}"))?;
    // The old holder, paused and woken, writes on after the rename.
    let late = dir.join("retired-3").join("journal-3-50");
    let mut f = fs::OpenOptions::new().append(true).open(&late).unwrap();
    std::io::Write::write_all(&mut f, &[0xcd; 30]).unwrap();
    fs::write(dir.join("retired-3").join("journal-3-90"), [0xcd; 20]).unwrap();
    check!(read_from(&o, "journal-3-1", 0)? == 100, "the first segment");
    let n = read_from(&o, "journal-3-50", 0)?;
    check!(n == 70, "read {n} of the last segment, past its 70");
    check!(read_from(&o, "journal-3-50", 70)? == 0, "read past the bound");
    check!(read_from(&o, "journal-3-90", 0)? == 0, "read a segment made after the bound");
    check!(read_from(&o, "boot-3", 0)? > 0, "the boot record is not bounded");
    Ok(())
}

/// Reads the file `name` of the retired folder of epoch `k` from `at`,
/// into a buffer of 256 bytes.
fn read_in(o: &Opened, k: u64, name: &str, at: u64) -> Result<usize, String> {
    let r = o.retired.iter().find(|r| r.epoch() == k).ok_or(format!("no retired folder {k}"))?;
    let f = r.open(name).map_err(|e| format!("{name}: {e}"))?;
    r.read_at(&f, at, &mut [0u8; 256]).map_err(|e| format!("{name}: {e}"))
}

/// Appends `n` bytes to a file, as a paused holder that woke would.
fn grow(path: &Path, n: usize) {
    let mut f = fs::OpenOptions::new().append(true).open(path).unwrap();
    std::io::Write::write_all(&mut f, &vec![0xcd; n]).unwrap();
}

/// Gap 3: a folder renamed by a life that crashed before its boot record
/// is named by no boot record, but this life still never reads past the
/// sizes it found at its open.
fn unnamed_folder_is_bounded_at_the_open() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    life_folder(&dir, "retired-5", 5, M3, &[(1, 100)]);
    plant(&dir, "lock", &lock_line(&who(4100), 6), OLD);
    let a = process(&w, who(ME));
    let o = open(&a, &dir).map_err(|e| format!("not taken: {e}"))?;
    check!(o.life.epoch() == 7 && retired_of(&o) == [(5, None)], "epoch {}, {:?}", o.life.epoch(), retired_of(&o));
    grow(&dir.join("retired-5").join("journal-5-1"), 30);
    let n = read_in(&o, 5, "journal-5-1", 0)?;
    check!(n == 100, "read {n} of a segment of 100 at the open");
    check!(read_in(&o, 5, "journal-5-1", 100)? == 0, "read past the size at the open");
    Ok(())
}

/// Gap 3: two live folders renamed in one open; the boot record names the
/// newer, and the older is bounded at the open all the same.
fn two_live_folders_are_both_bounded() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    life_folder(&dir, "e4", 4, M3, &[(1, 100)]);
    life_folder(&dir, "e5", 5, M3, &[(1, 80)]);
    plant(&dir, "lock", &lock_line(&who(4100), 5), OLD);
    let a = process(&w, who(ME));
    let o = open(&a, &dir).map_err(|e| format!("not taken: {e}"))?;
    check!(retired_of(&o) == [(4, None), (5, Some(80))], "retired {:?}", retired_of(&o));
    grow(&dir.join("retired-4").join("journal-4-1"), 30);
    grow(&dir.join("retired-5").join("journal-5-1"), 30);
    let (four, five) = (read_in(&o, 4, "journal-4-1", 0)?, read_in(&o, 5, "journal-5-1", 0)?);
    check!(four == 100 && five == 80, "read {four} of 100 and {five} of 80");
    Ok(())
}

/// Gap 3: a torn boot record names nothing, so the folder it named has no
/// bound of its own, and is still never read past its size at the open.
fn torn_boot_record_leaves_its_folder_bounded() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    life_folder(&dir, "retired-3", 3, M3, &[(1, 100)]);
    fs::create_dir(dir.join("retired-4")).unwrap();
    fs::write(dir.join("retired-4").join("boot-4"), [9u8; 5]).unwrap();
    plant(&dir, "lock", &lock_line(&who(4100), 4), OLD);
    let a = process(&w, who(ME));
    let o = open(&a, &dir).map_err(|e| format!("not taken: {e}"))?;
    check!(retired_of(&o) == [(3, None), (4, None)], "retired {:?}", retired_of(&o));
    grow(&dir.join("retired-3").join("journal-3-1"), 30);
    let n = read_in(&o, 3, "journal-3-1", 0)?;
    check!(n == 100, "read {n} of a segment of 100 at the open");
    Ok(())
}

/// Gap 4: a paused holder grows its first segment after the bound is
/// named and before the folder is handed out. Each segment's share stays
/// what it was at the rename: the first is not read past its 100 bytes,
/// and the second is read whole.
fn zombie_extending_a_segment_moves_no_share() -> Result<(), String> {
    let dir = Arc::new(Scratch::new());
    let w = World::new();
    life_folder(&dir, "e3", 3, M3, &[(1, 100), (50, 70)]);
    stale_lock(&dir);
    let a = process(&w, who(ME));
    let pause = a.pause(&[Op::CreateDir], "e4");
    let (a2, d2) = (Arc::clone(&a), Arc::clone(&dir));
    let opener = thread::spawn(move || open(&a2, &d2));
    check!(pause.arrived(), "the open never came to its own folder");
    grow(&dir.join("retired-3").join("journal-3-1"), 30);
    pause.go();
    let o = joined(opener, "the open")?.map_err(|e| format!("not taken: {e}"))?;
    let (first, past, second) =
        (read_in(&o, 3, "journal-3-1", 0)?, read_in(&o, 3, "journal-3-1", 100)?, read_in(&o, 3, "journal-3-50", 0)?);
    check!(first == 100 && past == 0, "the first segment: {first} from 0, {past} from 100");
    check!(second == 70, "the second segment: {second} of 70");
    Ok(())
}

/// A retired folder opens only its own files: a name with a `/` in it and a
/// name of another epoch are refused before the disk is touched, so no
/// read reaches past the folder or a file its limits do not name.
fn retired_open_refuses_other_names() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    life_folder(&dir, "retired-3", 3, M3, &[(1, 100)]);
    fs::write(dir.join("retired-3").join("journal-2-1"), [0xcd; 50]).unwrap();
    fs::write(dir.join("x-3"), [0xcd; 50]).unwrap();
    plant(&dir, "lock", &lock_line(&who(4100), 3), OLD);
    let a = process(&w, who(ME));
    let o = open(&a, &dir).map_err(|e| format!("not taken: {e}"))?;
    let r = o.retired.first().ok_or("no retired folder")?;
    for name in ["../x-3", "journal-2-1", "journal-3-1/"] {
        let before = a.log().len();
        let e = r.open(name).err().ok_or(format!("{name} opened"))?;
        check!(e.kind() == std::io::ErrorKind::InvalidInput, "{name}: {e}");
        check!(a.log().len() == before, "{name}: the disk was touched");
    }
    check!(r.open("journal-3-1").is_ok(), "its own segment refused");
    Ok(())
}

/// `.17`: a bound is shared by the segments in chain order: one that ends
/// in the middle of the second of three segments gives the first its
/// whole size, the second the rest of the bound, the third nothing.
fn bound_is_shared_in_chain_order() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    life_folder(&dir, "retired-3", 3, M3, &[(1, 100), (50, 70), (90, 50)]);
    life_folder_naming(&dir, "retired-4", 4, M3, &[], (3, 130));
    plant(&dir, "lock", &lock_line(&who(4100), 4), OLD);
    let a = process(&w, who(ME));
    let o = open(&a, &dir).map_err(|e| format!("not taken: {e}"))?;
    check!(retired_of(&o) == [(3, Some(130)), (4, None)], "retired {:?}", retired_of(&o));
    let reads =
        [read_in(&o, 3, "journal-3-1", 0)?, read_in(&o, 3, "journal-3-50", 0)?, read_in(&o, 3, "journal-3-90", 0)?];
    check!(reads == [100, 30, 0], "read {reads:?} of the bound 130");
    Ok(())
}

/// Each retired folder keeps the bound the boot record that renamed it
/// names, life after life.
fn older_folders_keep_the_bound_their_boot_record_names() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    let a = process(&w, who(ME));
    let o = open(&a, &dir).map_err(|e| format!("life 1: {e}"))?;
    let h = o.life.create("journal-1-1").map_err(|e| format!("{e}"))?;
    drop(h);
    fs::write(o.life.folder().join("journal-1-1"), [1u8; 100]).unwrap();
    o.life.release().map_err(|e| format!("{e}"))?;
    let o = open(&a, &dir).map_err(|e| format!("life 2: {e}"))?;
    check!(retired_of(&o) == [(1, Some(100))], "life 2: {:?}", retired_of(&o));
    o.life.release().map_err(|e| format!("{e}"))?;
    let o = open(&a, &dir).map_err(|e| format!("life 3: {e}"))?;
    check!(retired_of(&o) == [(1, Some(100)), (2, Some(0))], "life 3: {:?}", retired_of(&o));
    check!(o.life.member() != [0; 16], "member");
    Ok(())
}

/// `.18`: a roll makes a new file and unlinks the old: a reader of the old
/// file reads it whole.
fn roll_leaves_a_reader_whole() -> Result<(), String> {
    let dir = Scratch::new();
    let w = World::new();
    let a = process(&w, who(ME));
    let o = open(&a, &dir).map_err(|e| format!("not taken: {e}"))?;
    drop(o.life.create("tape-1-1").map_err(|e| format!("{e}"))?);
    let old = o.life.folder().join("tape-1-1");
    fs::write(&old, [7u8; 100]).unwrap();
    let mut reader = fs::File::open(&old).unwrap();
    o.life.roll("tape-1-1", "tape-1-2", 40).map_err(|e| format!("roll: {e}"))?;
    let mut all = Vec::new();
    reader.read_to_end(&mut all).unwrap();
    check!(all.len() == 100, "the reader read {} of 100", all.len());
    let new = fs::read(o.life.folder().join("tape-1-2")).unwrap_or_default();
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
    a.cut_after(Op::RemoveFile, "tape-1-1", Keep::Removals);
    let o = open(&a, &dir).map_err(|e| format!("not taken: {e}"))?;
    let h = o.life.create("tape-1-1").map_err(|e| format!("{e}"))?;
    let made =
        a.write_all_at(&h, 0, &[7u8; 100]).and_then(|()| a.sync_data(&h)).and_then(|()| a.sync_dir(o.life.folder()));
    made.map_err(|e| format!("tape-1-1: {e}"))?;
    let r = o.life.roll("tape-1-1", "tape-1-2", 40);
    check!(r.is_err(), "the roll ran past the cut");
    let (old, new) = (o.life.folder().join("tape-1-1"), o.life.folder().join("tape-1-2"));
    let (old, new) = (fs::read(old).unwrap_or_default(), fs::read(new).unwrap_or_default());
    check!(
        new == [7u8; 40] || old == [7u8; 100],
        "both lost: the old holds {} bytes, the new {}",
        old.len(),
        new.len()
    );
    Ok(())
}
