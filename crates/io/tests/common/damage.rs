//! Rows of the journal and of boot under damage and failing disks
//! (spec/SHELL.md 2.3 and 2.5): what a bad row, a torn batch, a failed
//! flush or a disk out of quota may cost, and sweeps that hold every flip,
//! every cut end and every second power cut to one plain list of the rows
//! sent.

use std::fs;
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::{Duration, Instant};

use ::io::boot::Refusal;
use ::io::dir::{self, Opened};
use ::io::disk::{Disk, Hooked, Op as Call};
use ::io::journal::{Buffer, Dials, Journal, Said, Stop};
use ::io::reader::JournalReader;
use ::io::segment::{Made, Maker, HEAD};
use ::io::server::Server;
use kernel::full::{Level, Space};
use kernel::{Back, Restore, Row, RowBody};
use wire::Reader;

use super::fault::{FaultDisk, Keep, Tear, World};
use super::jr::*;
use super::jrows::{first, flip, offset_of, reads_as, unflushed_then_cut, wait_row, write_all};
use super::server::{opts as server_opts, ports, Halts};
use super::{hook, opts, who, Scratch};
use crate::check;

/// The table.
pub const DAMAGE_ROWS: &[(&str, super::Row)] = &[
    ("an_older_folder_whose_first_row_is_bad_taints", an_older_folder_whose_first_row_is_bad_taints),
    ("a_boot_flush_that_fails_condemns", a_boot_flush_that_fails_condemns),
    ("a_spare_or_reserve_flush_that_fails_condemns", a_spare_or_reserve_flush_that_fails_condemns),
    ("a_row_torn_in_its_batch_is_no_row_past_a_hole", a_row_torn_in_its_batch_is_no_row_past_a_hole),
    ("bytes_inside_a_torn_batch_are_no_row", bytes_inside_a_torn_batch_are_no_row),
    ("a_second_torn_batch_is_not_looked_in", a_second_torn_batch_is_not_looked_in),
    ("a_disk_out_of_quota_is_a_full_disk", a_disk_out_of_quota_is_a_full_disk),
    ("data_is_refused_before_a_quota_stops_the_journal", data_is_refused_before_a_quota_stops_the_journal),
    ("no_room_to_name_a_segment_is_a_full_disk", no_room_to_name_a_segment_is_a_full_disk),
    ("no_room_for_the_hosts_file_is_a_full_disk", no_room_for_the_hosts_file_is_a_full_disk),
    ("a_spare_at_hand_is_given_before_the_reserve_is_made", a_spare_at_hand_is_given_before_the_reserve_is_made),
    ("a_maker_paused_through_a_takeover_stops_dir_held", a_maker_paused_through_a_takeover_stops_dir_held),
    ("a_failing_make_during_a_takeover_stops_dir_held", a_failing_make_during_a_takeover_stops_dir_held),
    ("a_first_hello_after_a_takeover_stops_dir_held", a_first_hello_after_a_takeover_stops_dir_held),
    ("a_disk_that_is_gone_at_a_make_condemns", a_disk_that_is_gone_at_a_make_condemns),
    ("no_damage_loses_a_row_in_silence", no_damage_loses_a_row_in_silence),
    ("a_second_power_cut_loses_no_row_boot_gave", a_second_power_cut_loses_no_row_boot_gave),
    ("the_reader_keeps_up_with_the_segments", the_reader_keeps_up_with_the_segments),
];

/// Small dials, so a few rows cross segments: segments of 1 KiB, a margin
/// of 384 bytes, rounds of 256, rows of 128 at most, pieces of 256.
const SMALL: Dials = Dials { segment: 1 << 10, margin: 384, cap: 256, row: 128, piece: 256 };

/// This life's journal under the small dials.
fn small(o: &Opened, b: &::io::boot::Booted) -> Result<Journal, String> {
    let look = o.life.look().map_err(|e| format!("the look: {e}"))?;
    Journal::start(o.life.files(), look, b.start.clone(), SMALL).map_err(|e| format!("the journal: {e}"))
}

/// Opens the dir on the real disk with `hook` run before each call.
fn open_hooked<F>(dir: &Scratch, before: F) -> Result<Opened, String>
where
    F: Fn(Call, &Path) -> io::Result<()> + Send + Sync + 'static,
{
    let disk: Arc<dyn Disk> = Arc::new(Hooked { hook: before, free: None });
    dir::open(disk, dir.path(), &opts(), hook().0).map_err(|e| format!("the open: {e}"))
}

/// `.16`: the first row of an older folder does not read. A later life
/// named its first segment past it, so the row was read and flushed once:
/// it is damage. Boot taints, and never takes the folder as empty, whether
/// the later life wrote a row or none, and when the bad row was the
/// folder's only one.
fn an_older_folder_whose_first_row_is_bad_taints() -> Result<(), String> {
    for (rows, later) in [(10, 0), (10, 1), (1, 0), (1, 1)] {
        let mut m = Machine::new();
        let (_d, _o, j, mut r) = first(&mut m)?;
        let all = r.entries(GA, rows, 200);
        write_all(&j, &all, 5)?;
        j.stop();
        let (_d2, o2) = m.life()?;
        let j2 = journal(&o2, booted(&o2)?.start)?;
        if later > 0 {
            write_all(&j2, &[r.hard(GA, 1)], 1)?;
        }
        j2.stop();
        let seg = m.path("retired-1/journal-1-1");
        flip(&seg, offset_of(&seg, 1).ok_or("row 1 is not there")? + 42);
        let (_d3, o3) = m.life()?;
        let refusal = refused(&o3).map_err(|e| format!("{later} rows in the later life: {e}, of {rows} flushed"))?;
        let want = vec![(GA.resource, GA.group)];
        check!(matches!(&refusal, Refusal::Tainted { groups, .. } if *groups == want), "boot: {refusal:?}");
    }
    Ok(())
}

/// `.12`: boot's own flush of a segment it read fails. The start stops
/// `dir-condemned`, and so does the next one: a flush is never tried
/// again, since the system may report the second one good with the bytes
/// lost.
fn a_boot_flush_that_fails_condemns() -> Result<(), String> {
    let dir = Scratch::new();
    let hosts = ports(1);
    let halts: Halts = Arc::default();
    let world = World::new();
    let start = |pid: u32, fail: bool| {
        if pid > 60 {
            world.kill(pid - 1);
        }
        let d = FaultDisk::new(who(pid), &world);
        if fail {
            d.fail_flush("journal-*");
        }
        let mut o = server_opts(&dir, &hosts, 0, &halts);
        o.disk = d;
        o.lease = super::DIALS;
        Server::start(o)
    };
    let s = start(60, false).map_err(|e| format!("the first start: {e}"))?;
    super::server::open(&s, "orders");
    check!(super::server::turn_until(&s, 10_000, super::server::leads), "this server leads both groups");
    check!(s.stop(), "the first stop");
    let named = |r: Result<Server, ::io::Refused>| match r {
        Err(r) => r.to_string(),
        Ok(_) => "a server that started".into(),
    };
    let failed = named(start(61, true));
    let next = named(start(62, false));
    check!(
        failed.starts_with("dir-condemned (129)") && next.starts_with("dir-condemned (129)"),
        "the start whose flush failed gave {failed}; the next one {next}"
    );
    Ok(())
}

/// `.12`: the flush of a spare, or of the reserve, fails. The journal
/// stops `condemned` with no segment asked for, and the next boot refuses
/// the dir.
fn a_spare_or_reserve_flush_that_fails_condemns() -> Result<(), String> {
    for file in ["spare-1-2", "reserve-1"] {
        let dir = Scratch::new();
        let failed = Arc::new(AtomicBool::new(false));
        let f = Arc::clone(&failed);
        let o = open_hooked(&dir, move |op, path| {
            if op == Call::SyncAll && path.ends_with(file) && !f.swap(true, Ordering::AcqRel) {
                return Err(io::Error::other("a planted flush error"));
            }
            Ok(())
        })?;
        let j = journal(&o, booted(&o)?.start)?;
        let stop = stopped(&j);
        let failed = failed.load(Ordering::Acquire);
        j.stop();
        o.life.release().map_err(|e| format!("the release: {e}"))?;
        let o2 = open_hooked(&dir, |_, _| Ok(()))?;
        let next = refused(&o2);
        check!(failed, "{file} was never flushed");
        check!(
            matches!(stop, Ok((_, Stop::Condemned(_)))) && matches!(next, Ok(Refusal::Condemned(_))),
            "{file}: its flush failed, the journal gave {stop:?}, the next boot {next:?}"
        );
    }
    Ok(())
}

/// `.5` and the page's "whole": past a hole in the rows no flush covered
/// lies only a row torn inside its batch. That row does not read whole, so
/// the end is torn: boot cuts it and keeps every marked row.
fn a_row_torn_in_its_batch_is_no_row_past_a_hole() -> Result<(), String> {
    let mut m = Machine::new();
    let all = unflushed_then_cut(&mut m, &[(GA, 1), (GB, 1)], Tear::Middle)?;
    let (_d2, o2) = m.life()?;
    reads_as(&o2, &all[..3])
}

/// `.5`: the last row is torn inside its batch, and what reached the disk
/// of the batch holds, as a value a user wrote, the bytes of a whole row.
/// Those are no row of the journal: boot cuts the torn end.
fn bytes_inside_a_torn_batch_are_no_row() -> Result<(), String> {
    let mut m = Machine::new();
    let (d, _o, j, mut r) = first(&mut m)?;
    let all = r.entries(GA, 3, 300);
    write_all(&j, &all, 3)?;
    send(&j, vec![with_a_row_inside(4)?], false)?;
    wait_row(&m.path("e1/journal-1-1"), 4)?;
    j.stop();
    d.tear(Tear::Prefix);
    d.power_cut_now(Keep::Nothing);
    let (_d2, o2) = m.life()?;
    reads_as(&o2, &all)
}

/// Entry `chain` of group A, whose batch holds in its first half, as a
/// value a user wrote, the bytes of a whole row numbered one higher.
fn with_a_row_inside(chain: u64) -> Result<Row, String> {
    let mut inside = Vec::new();
    ::io::journal::put(&mut inside, &Rows::from(chain + 1).hard(GB, 1), &mut ::io::journal::Offsets::default());
    let mut batch = Vec::new();
    wire::batch::begin(&mut batch);
    batch.resize(100, 7);
    batch.extend(inside);
    batch.resize(600, 7);
    let head = wire::batch::Head { resource: GA.resource, group: GA.group, term: 1, base: 10, time: 1 };
    wire::batch::seal(&mut batch, &head, 1).map_err(|e| format!("the batch: {e:?}"))?;
    Ok(Row { chain, group: GA, body: RowBody::Entry { index: chain, term: 1, batch } })
}

/// `.5`: two rows no flush covered, each torn inside its batch with its
/// head on the disk. The second starts right where the first one's length
/// ends, so it is known for a row, and a row's bytes inside its batch are a
/// user's value as they are in the first: boot cuts the torn end.
fn a_second_torn_batch_is_not_looked_in() -> Result<(), String> {
    let mut m = Machine::new();
    let (d, _o, j, mut r) = first(&mut m)?;
    let all = r.entries(GA, 3, 300);
    write_all(&j, &all, 3)?;
    send(&j, vec![with_a_row_inside(4)?, with_a_row_inside(5)?], false)?;
    wait_row(&m.path("e1/journal-1-1"), 5)?;
    j.stop();
    d.tear(Tear::Quarters);
    d.power_cut_now(Keep::Nothing);
    let (_d2, o2) = m.life()?;
    reads_as(&o2, &all)
}

/// `.13` and `.18`: a disk out of its user's quota has no room for the
/// next spare. The journal opens the reserve and then stops `disk-full`,
/// and the next boot reads every row: the dir is not condemned.
fn a_disk_out_of_quota_is_a_full_disk() -> Result<(), String> {
    let made = AtomicU32::new(0);
    // The first segment, the reserve and one spare fit.
    let stop = written_until_a_stop(move |op, _| op == Call::Reserve && made.fetch_add(1, Ordering::AcqRel) >= 3)?;
    check!(matches!(&stop, Some(Stop::Full(f)) if f.code == 71), "the stop: {stop:?}");
    Ok(())
}

/// `.15`: a quota with room for three segments, on a disk whose free count
/// says a tebibyte. Data is refused before the journal stops `disk-full`,
/// and taken again once the quota has room: a `Space` fed the journal's
/// posts, as Node holds it, leaves its room level and comes back to it. So
/// it goes for a quota of bytes, which a segment's blocks meet, and for one
/// of files, which its name does.
fn data_is_refused_before_a_quota_stops_the_journal() -> Result<(), String> {
    for call in [Call::Reserve, Call::CreateNew] {
        refused_before_a_quota_stops(call).map_err(|e| format!("a quota met at {call:?}: {e}"))?;
    }
    Ok(())
}

/// One quota, met at each make's `call`.
fn refused_before_a_quota_stops(call: Call) -> Result<(), String> {
    let (dir, made, over) = (Scratch::new(), AtomicU32::new(0), Arc::new(AtomicBool::new(true)));
    let used = Arc::clone(&over);
    let before = move |op, path: &Path| {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let make = op == call && ["spare-", "reserve-"].iter().any(|n| name.starts_with(n));
        let fits = !make || made.fetch_add(1, Ordering::AcqRel) < 3 || !used.load(Ordering::Acquire);
        fits.then_some(()).ok_or_else(no_quota)
    };
    let disk: Arc<dyn Disk> = Arc::new(Hooked { hook: before, free: Some(1 << 40) });
    let o = dir::open(disk, dir.path(), &opts(), hook().0).map_err(|e| format!("the open: {e}"))?;
    let j = journal(&o, booted(&o)?.start)?;
    let (mut r, mut space, mut wrote, mut marked) = (Rows::from(1), Space::new(), 0, 0);
    let end = Instant::now() + Duration::from_secs(20);
    for refused in [true, false] {
        while (space.level() != Level::Room) != refused {
            check!(Instant::now() < end, "20 s on, data is refused: {}, after {wrote} bytes of it", !refused);
            // A row at a time, and none while data is refused.
            if refused && marked == r.next - 1 {
                let rows = r.entries(GA, 1, 900);
                space.spent(rows[0].bytes());
                wrote += rows[0].bytes();
                send(&j, rows, true)?;
            }
            match j.said() {
                Some(Said::Free(f)) => _ = space.told(f.free, f.written, f.reserve, f.threads, f.room),
                Some(Said::Mark(m)) => marked = m.chain,
                Some(Said::Stop(s)) => return Err(format!("none refused in {wrote} bytes of data, and then {s:?}")),
                None => thread::sleep(Duration::from_millis(1)),
            }
        }
        over.store(false, Ordering::Release);
    }
    j.stop();
    Ok(())
}

/// `.13`: a name takes room in its folder, and a disk that copies on a
/// write takes some for the segment's head. With none for a spare's the
/// journal goes on in the reserve; with none for the reserve's too it stops
/// `disk-full`. The next boot reads every row.
fn no_room_to_name_a_segment_is_a_full_disk() -> Result<(), String> {
    for call in [Call::Rename, Call::WriteAllAt] {
        for both in [false, true] {
            // A segment's first write is its make's, the second its naming's.
            let headed = [AtomicBool::new(false), AtomicBool::new(false)];
            let stop = written_until_a_stop(move |op, path| {
                let which = ["spare-1-2", "reserve-1"].iter().position(|n| path.ends_with(n));
                let Some(k) = which.filter(|&k| op == call && (k == 0 || both)) else { return false };
                op == Call::Rename || headed[k].swap(true, Ordering::AcqRel)
            })?;
            let full = matches!(&stop, Some(Stop::Full(f)) if f.code == 71);
            check!(if both { full } else { stop.is_none() }, "{call:?}, the reserve's too: {both}: the stop: {stop:?}");
        }
    }
    Ok(())
}

/// The error of a user's quota used up.
fn no_quota() -> io::Error {
    io::Error::from_raw_os_error(nix::errno::Errno::EDQUOT as i32)
}

/// Up to 100 rows written across segments, on a disk whose quota is used up
/// at each call `over` names. The next boot must read every row. Gives the
/// journal's stop, if one came.
fn written_until_a_stop<F>(over: F) -> Result<Option<Stop>, String>
where
    F: Fn(Call, &Path) -> bool + Send + Sync + 'static,
{
    let dir = Scratch::new();
    let o = open_hooked(&dir, move |op, path| if over(op, path) { Err(no_quota()) } else { Ok(()) })?;
    let j = small(&o, &booted(&o)?)?;
    let (mut r, mut sent, mut stop) = (Rows::from(1), Vec::new(), None);
    while stop.is_none() && sent.len() < 100 {
        let rows = r.entries(GA, 1, 60);
        sent.extend(rows.clone());
        if send(&j, rows, true).is_err() {
            stop = until(&j, u64::MAX).1;
            break;
        }
        stop = until(&j, r.next - 1).1;
    }
    j.stop();
    o.life.release().map_err(|e| format!("the release: {e}"))?;
    let o2 = open_hooked(&dir, |_, _| Ok(()))?;
    let got = match boot_of(&o2) {
        Ok(b) => rows_of(&b),
        Err(e) => return Err(format!("the stop {stop:?}, then the next boot: {e:?}")),
    };
    check!(got.len() + 1 >= sent.len() && got[..] == sent[..got.len()], "boot read {:?}", chains(&got));
    Ok(stop)
}

/// HEAL 2.1's hosts file, on a disk with no room for it: a peer's first
/// `HELLO` stops the server `disk-full`, and once there is room the dir
/// starts again. No room says nothing bad of the disk.
fn no_room_for_the_hosts_file_is_a_full_disk() -> Result<(), String> {
    let (dir, other) = (Scratch::new(), Scratch::new());
    let hosts = ports(2);
    let (halts, others): (Halts, Halts) = Default::default();
    let mut o = server_opts(&dir, &hosts, 0, &halts);
    let hook = |op, path: &Path| {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if op == Call::WriteAllAt && name.starts_with("hosts-") {
            Err(no_quota())
        } else {
            Ok(())
        }
    };
    o.disk = Arc::new(Hooked { hook, free: None });
    let s = Server::start(o).map_err(|e| format!("the start: {e}"))?;
    let peer = Server::start(server_opts(&other, &hosts, 1, &others)).map_err(|e| format!("the peer: {e}"))?;
    let halted = super::server::turn_until(&s, 10_000, |_| !super::server::halted(&halts).is_empty());
    let _ = (s.stop(), peer.stop());
    let stop = super::server::halted(&halts);
    let next = Server::start(server_opts(&dir, &hosts, 0, &halts)).map(Server::stop).map_err(|e| e.to_string());
    check!(
        halted && stop.iter().all(|h| h.contains("disk-full")) && next.is_ok(),
        "the server stopped {stop:?}, and its next start gave {next:?}"
    );
    Ok(())
}

/// SHELL 2.3: the maker waits with its first spare made when the journal
/// asks. It names that spare before it makes the reserve: a slow make of the
/// reserve holds no write.
fn a_spare_at_hand_is_given_before_the_reserve_is_made() -> Result<(), String> {
    let mut m = Machine::new();
    let (d, o) = m.life()?;
    let (spare, reserve) = (d.pause(&[Call::CreateNew], "spare-1-1"), d.pause(&[Call::CreateNew], "reserve-1"));
    let ((ask, asks), (tell, made)) = (mpsc::channel(), mpsc::channel());
    let maker = Maker::start(o.life.files(), JD.segment, asks, tell, Arc::default()).map_err(|e| e.to_string())?;
    check!(spare.arrived(), "the first spare was never made");
    spare.go();
    // The maker's wait is no call of the disk's: it needs a moment.
    thread::sleep(Duration::from_millis(100));
    ask.send(1).map_err(|e| e.to_string())?;
    maker.thread().unpark();
    let named = made.recv_timeout(Duration::from_secs(2));
    let next = reserve.arrived();
    reserve.go();
    check!(
        matches!(named, Ok(Made::Named(_, false))) && next,
        "the ask's answer: {named:?}, the reserve made next: {next}"
    );
    Ok(())
}

/// `dir-lease.8` and `journal.12`: a process paused while its maker makes
/// a segment wakes after another took the dir and renamed its folder. The
/// make fails since the folder is gone, not since the disk is bad: the
/// journal stops `dir-held`.
fn a_maker_paused_through_a_takeover_stops_dir_held() -> Result<(), String> {
    for file in ["reserve-1", "spare-1-2"] {
        let mut m = Machine::new();
        let (d, o) = m.life()?;
        let pause = d.pause(&[Call::CreateNew], file);
        let j = journal(&o, booted(&o)?.start)?;
        let mut r = Rows::from(1);
        let all = r.entries(GA, 3, 100);
        write_all(&j, &all, 3)?;
        check!(pause.arrived(), "{file} was never made");
        let (_d2, o2) = m.life()?;
        reads_as(&o2, &all)?;
        pause.go();
        // A journal the make's failure does not stop looks at the lock at
        // its next flush.
        let stop = stopped(&j).or_else(|_| {
            send(&j, r.entries(GA, 1, 100), true)?;
            stopped(&j)
        });
        check!(matches!(stop, Ok((_, Stop::Held(_)))), "{file}: the paused holder's stop: {stop:?}");
    }
    Ok(())
}

/// `dir-lease.8` and `journal.12`: a process paused with its maker in a
/// make and its journal in the write that asks for the next segment. When it
/// wakes after a takeover the maker may fail and end before the ask: the
/// lock is lost, and the disk is not bad.
fn a_failing_make_during_a_takeover_stops_dir_held() -> Result<(), String> {
    let mut m = Machine::new();
    let (d, o) = m.life()?;
    let make = d.pause(&[Call::CreateNew], "spare-1-2");
    let j = journal(&o, booted(&o)?.start)?;
    let mut r = Rows::from(1);
    check!(make.arrived(), "the second spare was never made");
    let mut end = HEAD;
    loop {
        let row = r.entries(GA, 1, 4000);
        end += row[0].bytes();
        if JD.segment - end < JD.margin {
            let write = d.pause(&[Call::WriteAt], SEG);
            send(&j, row, true)?;
            check!(write.arrived(), "the last row was never written");
            let (_d2, _o2) = m.life()?;
            make.go();
            // The maker's end is no call of the disk's: it needs a moment.
            thread::sleep(Duration::from_millis(100));
            write.go();
            break;
        }
        write_all(&j, &row, 1)?;
    }
    let stop = stopped(&j);
    check!(matches!(stop, Ok((_, Stop::Held(_)))), "the paused holder's stop: {stop:?}");
    Ok(())
}

/// `dir-lease.8` and `journal.12`: a process paused as it keeps a peer's
/// first `HELLO` wakes after another took the dir and renamed its folder.
/// The hosts file fails since the folder is gone: the server stops
/// `dir-held`, and calls no disk bad.
fn a_first_hello_after_a_takeover_stops_dir_held() -> Result<(), String> {
    let (mut m, other) = (Machine::new(), Scratch::new());
    let hosts = ports(2);
    let (halts, others): (Halts, Halts) = Default::default();
    let d = m.process();
    let kept = d.pause(&[Call::CreateNew], "hosts-*");
    let mut o = server_opts(&m.dir, &hosts, 0, &halts);
    o.disk = Arc::<FaultDisk>::clone(&d);
    let s = Server::start(o).map_err(|e| format!("the start: {e}"))?;
    let peer = Server::start(server_opts(&other, &hosts, 1, &others)).map_err(|e| format!("the peer: {e}"))?;
    let came = (0..5).any(|_| kept.arrived());
    // The whole process is paused, its lease thread too.
    let lease = d.pause(&[Call::ReadSmall], "lock");
    let taken = m.life_as(::io::names::name("shop", &hosts[0])).map(|_| ());
    kept.go();
    let halted = super::server::turn_until(&s, 10_000, |_| !super::server::halted(&halts).is_empty());
    let stop = super::server::halted(&halts);
    drop(lease);
    let _ = (s.stop(), peer.stop());
    check!(came && taken.is_ok(), "the hosts file: {came}, the takeover: {taken:?}");
    check!(halted && stop[0].contains("dir-held"), "the paused holder stopped {stop:?}");
    Ok(())
}

/// `.12`: a disk that is gone, so every call on it fails, the look at the
/// lock too. The make that finds it stops the journal `dir-condemned` with
/// the disk's own words: nobody took the dir over.
fn a_disk_that_is_gone_at_a_make_condemns() -> Result<(), String> {
    let (dir, gone) = (Scratch::new(), AtomicBool::new(false));
    let o = open_hooked(&dir, move |op, path| {
        if op == Call::CreateNew && path.ends_with("spare-1-2") {
            gone.store(true, Ordering::Release);
        }
        match gone.load(Ordering::Acquire) {
            true => Err(io::Error::from_raw_os_error(nix::errno::Errno::EIO as i32)),
            false => Ok(()),
        }
    })?;
    let j = small(&o, &booted(&o)?)?;
    let stop = stopped(&j);
    check!(matches!(&stop, Ok((_, Stop::Condemned(_)))), "the disk is gone, and the journal's stop: {stop:?}");
    Ok(())
}

/// Where each row of a segment file starts, and where the last one ends.
fn starts(bytes: &[u8]) -> Vec<usize> {
    let mut r = Reader::new(bytes);
    let mut out = Vec::new();
    if r.journal_segment().is_ok() {
        loop {
            out.push(bytes.len() - usize::try_from(r.left()).unwrap_or(0));
            if r.log_row().is_err() {
                break;
            }
        }
    }
    out
}

/// `.3`, `.4`, `.5` and `.16`, against the plain list of the rows sent:
/// three lives, the second of no row, the first and the last of several
/// segments. One byte flipped anywhere in a row: boot refuses, or gives
/// every row but the journal's last, and that only for a byte of the last
/// row. In a segment's head: it refuses or gives every row. The newest
/// segment's bytes lost from any place on, zeros or old bytes in theirs:
/// boot gives every row before that place and no other. Bytes past its
/// last row: every row.
fn no_damage_loses_a_row_in_silence() -> Result<(), String> {
    let mut m = Machine::new();
    let mut all: Vec<Row> = Vec::new();
    let mut r = Rows::from(1);
    for life in 0..3 {
        let (_d, o) = m.life()?;
        let b = booted(&o)?;
        check!(rows_of(&b) == all, "life {life} read {:?}", chains(&rows_of(&b)));
        let j = small(&o, &b)?;
        let mut own = Vec::new();
        for k in 0..if life == 1 { 0 } else { 8 } {
            own.extend(r.entries(if k % 2 == 0 { GA } else { GB }, 2, 60));
            own.push(r.hard(GA, 1));
        }
        if !own.is_empty() {
            write_all(&j, &own, 3)?;
        }
        j.stop();
        all.extend(own);
    }
    let (_d, o) = m.life()?;
    check!(rows_of(&booted(&o)?) == all, "the whole journal");
    let mut segs: Vec<(u64, std::path::PathBuf)> = Vec::new();
    for e in [1, 3] {
        for f in fs::read_dir(m.path(&format!("retired-{e}"))).map_err(|e| e.to_string())?.flatten() {
            let name = f.file_name().into_string().unwrap_or_default();
            if let Some(n) = name.strip_prefix(&format!("journal-{e}-")).and_then(|n| n.parse().ok()) {
                segs.push((n, f.path()));
            }
        }
    }
    segs.sort_unstable();
    let last = all.last().map_or(0, |r| r.chain);
    // What boot gave: the rows' count, or none when it refused.
    let gave = |what: &str| -> Result<Option<usize>, String> {
        match boot_of(&o) {
            Err(::io::boot::Error::Refused(_)) => Ok(None),
            Err(e) => Err(format!("{what}: {e:?}")),
            Ok(b) => {
                let got = rows_of(&b);
                check!(got.len() <= all.len() && got[..] == all[..got.len()], "{what}: rows {:?}", chains(&got));
                Ok(Some(got.len()))
            }
        }
    };
    let mut seen = [0u32; 2];
    for (n, path) in &segs {
        let good = fs::read(path).map_err(|e| e.to_string())?;
        let at = starts(&good);
        let end = at.last().copied().unwrap_or(0);
        let head = usize::try_from(HEAD).unwrap_or(45);
        for x in (0..end).step_by(3) {
            let mut bad = good.clone();
            bad[x] ^= 1 << (x % 8);
            fs::write(path, bad).map_err(|e| e.to_string())?;
            let k = at.iter().rposition(|&a| a <= x);
            let of_last = x >= head && k.is_some_and(|k| n + u64::try_from(k).unwrap_or(0) == last);
            let got = gave(&format!("segment {n}, byte {x} flipped"))?;
            seen[usize::from(got.is_some())] += 1;
            let ok = match got {
                None => !of_last,
                Some(rows) => rows == all.len() - usize::from(of_last) && (of_last || x < head),
            };
            check!(ok, "segment {n}, byte {x} flipped, of the last row: {of_last}: boot gave {got:?} of {}", all.len());
        }
        fs::write(path, &good).map_err(|e| e.to_string())?;
    }
    check!(seen[0] > 0 && seen[1] > 0, "refused and read: {seen:?}");
    let Some((n, path)) = segs.last() else { return Err("no segment".into()) };
    let good = fs::read(path).map_err(|e| e.to_string())?;
    let at = starts(&good);
    let (from, end) = (at.first().copied().unwrap_or(0), at.last().copied().unwrap_or(0));
    let before = usize::try_from(n - 1).unwrap_or(0);
    for x in from..=end {
        for fill in [0u8, 1, 0xff] {
            let mut bad = good.clone();
            bad[x..].fill(fill);
            fs::write(path, bad).map_err(|e| e.to_string())?;
            let whole = at.iter().filter(|&&a| a > from && a <= x).count();
            let got = gave(&format!("the end cut at {x}, {fill} after"))?;
            // A byte lost that read as the fill is no loss.
            let same = good[x..end].iter().take_while(|&&b| b == fill).count();
            let most = at.iter().filter(|&&a| a > from && a <= x + same).count();
            check!(
                got.is_some_and(|g| (before + whole..=before + most).contains(&g)),
                "the end cut at {x}, {fill} after: boot gave {got:?}, not {}",
                before + whole
            );
        }
    }
    fs::write(path, &good).map_err(|e| e.to_string())
}

/// The rows the first life of the second sweep has flushed; one more is
/// only written.
const FLUSHED: u64 = 7;

/// One run of the second sweep: a first life dies with a row no flush
/// covered in the system's cache, the power goes at the second life's call
/// `at`, if one is given, and a third life boots. Gives how many calls the
/// second life made.
fn cut_twice(at: Option<(u64, Tear, Keep)>) -> Result<u64, String> {
    let mut m = Machine::new();
    let (d1, o1) = m.life()?;
    let j = small(&o1, &booted(&o1)?)?;
    let mut r = Rows::from(1);
    let mut sent = r.entries(GA, 7, 60);
    write_all(&j, &sent, 2)?;
    let loose = r.entries(GB, 1, 60);
    send(&j, loose.clone(), false)?;
    // Rows of 117 bytes: the first segment takes six before less than the
    // margin is left.
    wait_row(&m.path("e1/journal-1-7"), loose[0].chain)?;
    sent.extend(loose);
    d1.kill();
    drop(j);
    let d2 = m.process();
    if let Some((call, tear, keep)) = at {
        d2.tear(tear);
        d2.cut_after_call(call, keep);
    }
    // The last row the third life must read.
    let mut least = FLUSHED;
    let second = super::open(&d2, &m.dir);
    if let Ok(o2) = &second {
        if let Ok(b2) = boot_of(o2) {
            check!(rows_of(&b2) == sent, "{at:?}: the second boot read {:?}", chains(&rows_of(&b2)));
            least = r.next - 1;
            let own = r.entries(GC, 4, 60);
            if let Ok(j2) = small(o2, &b2) {
                for part in own.chunks(2) {
                    if send(&j2, part.to_vec(), true).is_err() {
                        break;
                    }
                    let (marks, stop) = until(&j2, part[1].chain);
                    least = marks.into_iter().fold(least, u64::max);
                    if stop.is_some() || d2.down() {
                        break;
                    }
                }
                j2.stop();
            }
            sent.extend(own);
        }
    }
    let calls = d2.calls();
    d2.clear_cut();
    drop((second, o1));
    let (_d3, o3) = m.life().map_err(|e| format!("{at:?}: {e}"))?;
    let got = rows_of(&booted(&o3).map_err(|e| format!("{at:?}: {e}"))?);
    let read = got.last().map_or(0, |r| r.chain);
    check!(got.len() <= sent.len() && got[..] == sent[..got.len()], "{at:?}: the third boot read {:?}", chains(&got));
    check!(read >= least, "{at:?}: the third boot read to {read}, short of {least}");
    Ok(calls)
}

/// The second power cut (SHELL 2.5): the power goes after each call of a
/// second life in turn, from its open through its boot and its own rows to
/// its stop. The third life reads every row marked in either life, and
/// every row the second one's boot gave, since that life may have acted on
/// them; and only rows sent, in order.
fn a_second_power_cut_loses_no_row_boot_gave() -> Result<(), String> {
    for call in 0..cut_twice(None)? {
        let (tear, keep) = [(Tear::Lost, Keep::Nothing), (Tear::Prefix, Keep::Nothing), (Tear::Lost, Keep::Removals)]
            [usize::try_from(call % 3).unwrap_or(0)];
        cut_twice(Some((call, tear, keep)))?;
    }
    Ok(())
}

/// The reader beside the journal thread and the maker: after each mark,
/// with rows still coming and segments being named, a restore to the mark
/// gives every row to it, and a read-back of a range drawn gives what a
/// plain list of the group's entries, its cuts applied, holds.
fn the_reader_keeps_up_with_the_segments() -> Result<(), String> {
    let mut m = Machine::new();
    let (_d, o) = m.life()?;
    let b = booted(&o)?;
    let j = small(&o, &b)?;
    let Opened { life, retired } = o;
    let mut reader = JournalReader::new(retired, &b, life.files(), SMALL.piece);
    let mut r = Rows::from(1);
    let mut all: Vec<Row> = Vec::new();
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    let mut draw = move |n: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % n
    };
    let (mut backs, mut top) = (0, 0u64);
    for step in 0..150u64 {
        let mut rows = Vec::new();
        if top > 3 && draw(6) == 0 {
            let from = top - draw(3);
            rows.push(r.cut(GA, from));
            top = from - 1;
        }
        let n = 1 + draw(3);
        rows.extend(r.entries(GA, usize::try_from(n).unwrap_or(1), 60));
        top += n;
        if draw(3) == 0 {
            rows.extend(r.entries(GB, 1, 60));
        }
        all.extend(rows.iter().cloned());
        // A step sends five rows at most and every fourth asks for a flush,
        // so the mark can come within 25 rows of the end.
        let flush = step % 4 == 0 || draw(3) != 0;
        j.send(Buffer { thread: 0, rows, flush, room: 0 }).map_err(|_| "the journal is gone")?;
        let sent = u64::try_from(all.len()).unwrap_or(0);
        let end = Instant::now() + Duration::from_secs(3);
        while j.durable() + 25 < sent {
            check!(Instant::now() < end, "step {step}: {} of {sent} rows durable", j.durable());
            thread::sleep(Duration::from_micros(100));
        }
        let mark = j.durable();
        if mark == 0 {
            continue;
        }
        let held = &all[..usize::try_from(mark).unwrap_or(0)];
        if step % 5 == 0 {
            let ask = Restore { resource: GA.resource, group: None, last: mark };
            let got = reader.restore(&ask, mark).map_err(|e| format!("step {step}: the restore to {mark}: {e}"))?;
            let got: Vec<Row> = got.into_iter().flat_map(|p| p.rows).collect();
            check!(got == held, "step {step}: the restore to {mark} gave {:?}", chains(&got));
        }
        let mut log: Vec<(u64, u64, Vec<u8>)> = Vec::new();
        for row in held.iter().filter(|r| r.group == GA) {
            match &row.body {
                RowBody::Entry { index, term, batch } => log.push((*index, *term, batch.clone())),
                RowBody::Member { index, term, .. } => log.push((*index, *term, Vec::new())),
                RowBody::Cut { from } => log.retain(|e| e.0 < *from),
                RowBody::Hard { .. } => {}
            }
        }
        let most = u64::try_from(log.len()).unwrap_or(0);
        if most == 0 {
            continue;
        }
        let first = 1 + draw(most);
        let last = first + draw(most - first + 2);
        let got = reader
            .back(&Back { group: GA, voter: 1, first, last }, mark)
            .map_err(|e| format!("step {step}: {first} to {last} under {mark}: {e}"))?;
        let want = (last <= most).then(|| {
            let (a, b) = (usize::try_from(first - 1).unwrap_or(0), usize::try_from(last).unwrap_or(0));
            log[a..b].to_vec()
        });
        check!(got.map(|g| g.entries) == want, "step {step}: {first} to {last} under {mark}");
        backs += 1;
    }
    j.stop();
    check!(backs > 50, "only {backs} read-backs");
    Ok(())
}
