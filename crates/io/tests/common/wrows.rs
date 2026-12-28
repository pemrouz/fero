//! The rows of the journal's written spares (spec/SHELL.md 2.3,
//! "Segments"; probes/disk/README.md, design C), and of a segment used
//! again. Each is a machine of `jr.rs`, its journal's dials with `written`
//! set, or its disk giving each segment made the bytes of old rows.
//!
//! - A spare is made whole, then filled a step at a time, each step
//!   flushed; with the dial at 0 the maker makes no call more.
//! - An ask during a fill gets the spare as it is, and no fill reaches a row
//!   after; the power cut at every call of a life with written spares.
//! - A fill with no room removes the spare, and each post on the way says
//!   the free space there is; a maker taken over during a fill names nothing;
//!   a stop during a fill ends after its step and leaves no file.
//! - Old rows in a segment's unwritten rest are never read, however the life
//!   ended; a hole with whole rows after it taints there as over zeros.

use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use ::io::boot::Refusal;
use ::io::dir::Opened;
use ::io::disk::Hooked;
use ::io::journal::{Buffer, Dials, Journal, Offsets, Said, Start, Stop};
use ::io::segment::HEAD;
use ::io::server::Server;
use kernel::Row;

use super::fault::{FaultDisk, Keep, Op, Tear};
use super::jr::*;
use super::jrows::{offset_of, reads_as, sweep, wait_row, write_all, SMALL};
use super::jspace::{made, ROOM};
use super::server::{opts, ports, Halts};
use super::Scratch;
use crate::check;

/// The table.
pub const WRITTEN_ROWS: &[(&str, super::Row)] = &[
    ("a_written_spare_is_filled_and_flushed_before_the_start", a_written_spare_is_filled_and_flushed_before_the_start),
    ("a_server_is_up_only_once_its_first_spares_are_written", a_server_is_up_only_once_its_first_spares_are_written),
    ("with_no_written_spare_the_maker_makes_no_call_more", with_no_written_spare_the_maker_makes_no_call_more),
    ("no_fill_reaches_a_row", no_fill_reaches_a_row),
    ("a_fill_with_no_room_removes_its_spare", a_fill_with_no_room_removes_its_spare),
    ("a_quota_met_in_a_fill_counts_no_free_space", a_quota_met_in_a_fill_counts_no_free_space),
    ("a_failed_flush_in_a_fill_condemns", a_failed_flush_in_a_fill_condemns),
    ("a_maker_taken_over_in_a_fill_names_nothing", a_maker_taken_over_in_a_fill_names_nothing),
    ("a_stop_during_a_fill_ends_after_its_step", a_stop_during_a_fill_ends_after_its_step),
    ("old_rows_past_the_end_are_never_read", old_rows_past_the_end_are_never_read),
    ("a_hole_over_old_rows_taints", a_hole_over_old_rows_taints),
    ("a_new_head_over_an_old_batch_reads_whole", a_new_head_over_an_old_batch_reads_whole),
    ("old_rows_with_the_next_chain_numbers_are_read_on", old_rows_with_the_next_chain_numbers_are_read_on),
    ("power_cut_at_every_call_over_old_rows", power_cut_at_every_call_over_old_rows),
    ("power_cut_at_every_call_with_written_spares", power_cut_at_every_call_with_written_spares),
];

/// The tables' dials with `n` spares kept written.
fn written(n: u32) -> Dials {
    Dials { written: n, ..JD }
}

/// The steps of one spare's fill under the tables' dials: a quarter of a
/// round's cap each.
const STEPS: usize = 64;

/// A machine's first life and its journal under `dials`.
fn start(m: &mut Machine, dials: Dials) -> Result<(Arc<FaultDisk>, Opened, Journal), String> {
    let (d, o) = m.life()?;
    let j = journal_with(&o, booted(&o)?.start, dials)?;
    Ok((d, o, j))
}

/// The calls made on a file, by the name it was made by.
fn calls_on(d: &FaultDisk, name: &str) -> Vec<Op> {
    d.log().iter().filter(|c| c.path.ends_with(name)).map(|c| c.op).collect()
}

/// Waits until `ok`, for 3 s at most.
fn wait(what: &str, ok: impl Fn() -> bool) -> Result<(), String> {
    let end = Instant::now() + Duration::from_secs(3);
    while !ok() {
        check!(Instant::now() < end, "never: {what}");
        thread::sleep(Duration::from_millis(1));
    }
    Ok(())
}

/// The spares and reserves in the machine's first folder.
fn unnamed(folder: &Path) -> Vec<String> {
    let names = fs::read_dir(folder).into_iter().flatten().flatten().filter_map(|e| e.file_name().into_string().ok());
    names.filter(|n| n.starts_with("spare-") || n.starts_with("reserve-")).collect()
}

/// `.11` and `.18`, with two spares written before the start: when the wait
/// ends each was made as any spare is, then written to its end in steps,
/// each step flushed, and the first segment is named only then. The spare
/// after them is not filled. Rows across them all read back.
fn a_written_spare_is_filled_and_flushed_before_the_start() -> Result<(), String> {
    let mut m = Machine::new();
    let (d, _o, j) = start(&mut m, Dials { first: 2, ..JD })?;
    j.wait_first();
    let mut want = vec![Op::CreateNew, Op::WriteAllAt, Op::Reserve, Op::SyncAll];
    want.extend([Op::WriteAllAt, Op::SyncData].repeat(STEPS));
    for spare in ["spare-1-1", "spare-1-2"] {
        let got = calls_on(&d, spare);
        check!(got.starts_with(&want), "{spare} before the start: {} calls, {got:?}", got.len());
    }
    let log = d.log();
    let named = log.iter().position(|c| c.op == Op::Rename && c.path.ends_with("spare-1-1"));
    let last = log.iter().rposition(|c| c.op == Op::SyncData && c.path.ends_with("spare-1-2"));
    check!(
        named.is_none_or(|n| last.is_some_and(|l| l < n)),
        "the first segment named at {named:?}, filled at {last:?}"
    );
    let all = Rows::from(1).entries(GA, 200, 900);
    write_all(&j, &all, 3)?;
    j.stop();
    let third = calls_on(&d, "spare-1-3");
    let whole = third.iter().filter(|&&op| op == Op::WriteAllAt).count();
    check!(third.contains(&Op::Rename) && whole == 2, "spare-1-3, the first after the start's: {third:?}");
    check!(unnamed(&m.path("e1")).is_empty(), "a clean stop left {:?}", unnamed(&m.path("e1")));
    d.power_cut_now(Keep::Nothing);
    let (_d2, o2) = m.life()?;
    reads_as(&o2, &all)
}

/// With `first`, a server's start gives back once both spares are filled:
/// each of their steps, a quarter of a round's cap, was flushed.
fn a_server_is_up_only_once_its_first_spares_are_written() -> Result<(), String> {
    let (dir, halts, steps) = (Scratch::new(), Halts::default(), Arc::new(AtomicU64::new(0)));
    let flushed = Arc::clone(&steps);
    let hook = move |op, path: &Path| {
        if op == Op::SyncData && path.file_name().is_some_and(|n| n.to_string_lossy().starts_with("spare-")) {
            flushed.fetch_add(1, Ordering::AcqRel);
        }
        Ok(())
    };
    let mut o = opts(&dir, &ports(1), 0, &halts);
    o.disk = Arc::new(Hooked { hook, free: None });
    o.journal = Dials { segment: 4 << 20, margin: (1 << 20) + 4096, cap: 1 << 20, first: 2, ..Dials::SHELL };
    let s = Server::start(o).map_err(|e| format!("the start: {e}"))?;
    let at_start = steps.load(Ordering::Acquire);
    s.stop();
    check!(at_start >= 32, "up after {at_start} of the first spares' 32 steps");
    Ok(())
}

/// The dial at 0: a spare's calls are its make's and its naming's, no more.
fn with_no_written_spare_the_maker_makes_no_call_more() -> Result<(), String> {
    let mut m = Machine::new();
    let (d, _o, j) = start(&mut m, JD)?;
    made(&m, &["spare-1-2", "reserve-1"])?;
    write_all(&j, &Rows::from(1).entries(GA, 3, 900), 3)?;
    j.stop();
    let make = [Op::CreateNew, Op::WriteAllAt, Op::Reserve, Op::SyncAll];
    let mut first = make.to_vec();
    first.extend([Op::WriteAllAt, Op::SyncData, Op::Rename, Op::WriteAt, Op::SyncData]);
    let mut left = make.to_vec();
    left.push(Op::RemoveFile);
    for (name, want) in [("spare-1-1", &first), ("spare-1-2", &left), ("reserve-1", &left)] {
        check!(calls_on(&d, name) == *want, "{name}: {:?}, not {want:?}", calls_on(&d, name));
    }
    check!(calls_on(&d, "spare-1-3").is_empty(), "a second spare was made");
    Ok(())
}

/// `.1` and `.2`, the ways a fill could lose a round: the maker is held in
/// the first step of a fill when the journal asks for the segment. The ask
/// is answered after that step, with the spare as it is. The rows then
/// written there, marked, are read back after a power cut: the fill never
/// began at the segment's head, and never went on once it was named.
fn no_fill_reaches_a_row() -> Result<(), String> {
    let mut m = Machine::new();
    let (d, o) = m.life()?;
    let pause = d.pause(&[Op::SyncData], "spare-1-2");
    let j = journal_with(&o, booted(&o)?.start, written(1))?;
    check!(pause.arrived(), "no fill of spare-1-2");
    let mut r = Rows::from(1);
    // 48 rows of 1,057 bytes leave less than the margin: the ask.
    let mut all = r.entries(GA, 48, 1000);
    write_all(&j, &all, 2)?;
    pause.go();
    let more = r.entries(GB, 20, 1000);
    write_all(&j, &more, 2)?;
    all.extend(more);
    // The next spare is whole: what the maker had to do is done.
    wait("spare-1-3 filled", || calls_on(&d, "spare-1-3").len() == 4 + 2 * STEPS)?;
    let filled = calls_on(&d, "spare-1-2").iter().filter(|&&op| op == Op::WriteAllAt).count();
    check!(filled < STEPS, "the ask waited for the whole fill: {filled} whole writes");
    j.stop();
    d.power_cut_now(Keep::Nothing);
    let (_d2, o2) = m.life()?;
    reads_as(&o2, &all)
}

/// The free space posted next, asked for by a change of the snapshot room.
fn free_now(j: &Journal, room: u64) -> Result<u64, String> {
    while j.said().is_some() {}
    j.send(Buffer { thread: 0, rows: Vec::new(), flush: false, room }).map_err(|_| "the journal is gone")?;
    let end = Instant::now() + Duration::from_secs(3);
    while Instant::now() < end {
        match j.said() {
            Some(Said::Free(f)) if f.room == room => return Ok(f.free),
            Some(Said::Stop(s)) => return Err(format!("the journal stopped: {s:?}")),
            _ => thread::sleep(Duration::from_millis(1)),
        }
    }
    Err("no post".into())
}

/// `.13`, `.15` and `.18`: a fill that finds no room. The free space posted
/// is the disk's and the room of each segment made, before the fill, during
/// it, and once the spare is removed whole, when its blocks are free again.
/// The journal takes no harm: with room for the blocks alone it goes on in
/// spares not filled, and never opens the reserve.
fn a_fill_with_no_room_removes_its_spare() -> Result<(), String> {
    let mut m = Machine::new();
    let (d, o) = m.life()?;
    let make = d.pause(&[Op::CreateNew], "spare-1-2");
    let j = journal_with(&o, booted(&o)?.start, written(1))?;
    check!(make.arrived(), "spare-1-2 was never made");
    // Less free than a segment once the spare is made, so the count stands
    // and no quota is guessed.
    let (seg, each) = (JD.segment, JD.segment - HEAD);
    let disk = seg + 5_000;
    d.room(disk);
    d.fills(3);
    let fill = d.pause(&[Op::SyncData], "spare-1-2");
    check!(free_now(&j, 1)? == disk + each, "before the spare: {} free", free_now(&j, 2)?);
    make.go();
    check!(fill.arrived(), "no fill of spare-1-2");
    let during = free_now(&j, 3)?;
    check!(during == disk - seg + 2 * each, "during the fill: {during} free");
    fill.go();
    wait("spare-1-2 removed", || calls_on(&d, "spare-1-2").contains(&Op::RemoveFile))?;
    check!(!m.path("e1/spare-1-2").exists(), "the spare is still there");
    let after = free_now(&j, 4)?;
    check!(after == disk + each, "after the spare was removed: {after} free, not {}", disk + each);
    check!(calls_on(&d, "spare-1-3").is_empty(), "a make was tried again with no ask");
    let all = Rows::from(1).entries(GA, 60, 1000);
    write_all(&j, &all, 2)?;
    check!(m.path("e1/journal-1-49").exists() && m.path("e1/reserve-1").exists(), "not a spare, but the reserve");
    j.stop();
    let (_d2, o2) = m.life()?;
    reads_as(&o2, &all)
}

/// `.15` under a quota: a fill finds no room where the disk's count says
/// there is much. The count is then posted as none until a wait finds
/// nothing missing, and data is taken again with no ask once the quota has
/// room.
fn a_quota_met_in_a_fill_counts_no_free_space() -> Result<(), String> {
    let mut m = Machine::new();
    let (d, o) = m.life()?;
    d.fills(2);
    d.room(ROOM);
    let j = journal_with(&o, booted(&o)?.start, written(1))?;
    wait("spare-1-2 removed", || calls_on(&d, "spare-1-2").contains(&Op::RemoveFile))?;
    let each = JD.segment - HEAD;
    let used_up = free_now(&j, 1)?;
    check!(used_up <= 2 * each, "{used_up} free under a quota used up");
    d.fills(u64::MAX);
    let end = Instant::now() + Duration::from_secs(5);
    let mut room = 2;
    while free_now(&j, room)? < ROOM - 4 * JD.segment {
        check!(Instant::now() < end, "5 s on, the count is still none");
        room += 1;
    }
    j.stop();
    Ok(())
}

/// `.12`: a step's flush that fails is never tried again: the journal stops
/// `condemned` with no segment asked for, and the next boot refuses.
fn a_failed_flush_in_a_fill_condemns() -> Result<(), String> {
    let mut m = Machine::new();
    let (d, o) = m.life()?;
    d.fail_flush("spare-1-2");
    let j = journal_with(&o, booted(&o)?.start, written(1))?;
    let stop = stopped(&j);
    j.stop();
    check!(matches!(stop, Ok((_, Stop::Condemned(_)))), "the stop: {stop:?}");
    let (_d2, o2) = m.life()?;
    let refusal = refused(&o2)?;
    check!(matches!(refusal, Refusal::Condemned(_)), "boot: {refusal:?}");
    Ok(())
}

/// `dir-lease.8` and `.15`: a holder paused during a fill, a segment asked
/// for, wakes after another took the dir. It names no segment, in its old
/// folder or a new one, and its journal stops `dir-held`.
fn a_maker_taken_over_in_a_fill_names_nothing() -> Result<(), String> {
    let mut m = Machine::new();
    let (d, o) = m.life()?;
    let pause = d.pause(&[Op::SyncData], "spare-1-2");
    let j = journal_with(&o, booted(&o)?.start, written(1))?;
    check!(pause.arrived(), "no fill of spare-1-2");
    let mut r = Rows::from(1);
    let mut all = r.entries(GA, 48, 1000);
    write_all(&j, &all, 2)?;
    let (_d2, o2) = m.life()?;
    let b2 = booted(&o2)?;
    pause.go();
    let stop = stopped(&j).or_else(|_| {
        send(&j, r.entries(GA, 1, 100), true)?;
        stopped(&j)
    });
    drop(j);
    let names: Vec<String> = ["e1", "e2", "retired-1"]
        .iter()
        .flat_map(|f| fs::read_dir(m.path(f)).into_iter().flatten().flatten())
        .filter_map(|e| e.file_name().into_string().ok().filter(|n| n.starts_with("journal-")))
        .collect();
    check!(names == ["journal-1-1"], "after the takeover: segments {names:?}");
    check!(matches!(stop, Ok((_, Stop::Held(_)))), "the paused holder's stop: {stop:?}");
    let j2 = journal(&o2, b2.start.clone())?;
    let own = Rows::from(b2.start.next).entries(GB, 3, 200);
    write_all(&j2, &own, 3)?;
    j2.stop();
    all.extend(own);
    let (_d3, o3) = m.life()?;
    reads_as(&o3, &all)
}

/// A clean stop during a fill, the start's own fills too: the rows given
/// before it are written, the maker makes a step or two more and not the
/// fill's rest, and no spare and no reserve is left, even after a power cut.
fn a_stop_during_a_fill_ends_after_its_step() -> Result<(), String> {
    for (first, file) in [(0, "spare-1-2"), (4, "spare-1-1")] {
        let mut m = Machine::new();
        let (d, o) = m.life()?;
        let pause = d.pause(&[Op::SyncData], file);
        let j = journal_with(&o, booted(&o)?.start, Dials { first, ..written(4) })?;
        let all = Rows::from(1).entries(GA, 3, 300);
        send(&j, all.clone(), true)?;
        // Without `first` spare-1-1 is named, and its rows marked, at once.
        if first == 0 {
            mark(&j, 3)?;
        }
        check!(pause.arrived(), "no fill of {file}");
        let stopper = thread::spawn(move || j.stop());
        thread::sleep(Duration::from_millis(50));
        let before = d.log().len();
        pause.go();
        check!(stopper.join().is_ok(), "the stop panicked");
        let log = d.log();
        let fills = log[before..].iter().filter(|c| c.op == Op::WriteAllAt).count();
        // The naming's own write, and the step after it at the most.
        check!(fills <= 3, "first {first}: {fills} whole writes after the stop");
        d.power_cut_now(Keep::Nothing);
        check!(unnamed(&m.path("e1")).is_empty(), "first {first}: left {:?}", unnamed(&m.path("e1")));
        let (_d2, o2) = m.life()?;
        reads_as(&o2, &all).map_err(|e| format!("first {first}: {e}"))?;
    }
    Ok(())
}

// ---- a segment used again ----

/// The first chain number of a life that writes over old rows, past each of
/// theirs.
const NEXT: u64 = 1000;

/// A whole segment of old rows as they lay on the disk, their chain numbers
/// from 1, of `groups` in turn, each batch of `len` bytes, the first row
/// `shift` bytes past the head. Their offsets are not those of the new rows:
/// a log never holds two batches of one term at one offset.
fn old_rows(size: u64, groups: &[wire::tape::Group], len: usize, shift: usize) -> Vec<u8> {
    let size = usize::try_from(size).unwrap();
    let mut out = vec![0u8; usize::try_from(HEAD).unwrap() + shift];
    let (mut r, mut offsets) = (Rows::from(1), Offsets::default());
    for &g in groups {
        r.entries(g, 100, len);
    }
    while out.len() < size {
        for &g in groups {
            ::io::journal::put(&mut out, &r.entries(g, 1, len)[0], &mut offsets);
        }
    }
    assert!(r.next < NEXT, "old rows up to {}", r.next);
    out.truncate(size);
    out
}

/// How a life over old rows ends.
#[derive(Clone, Copy, Debug)]
enum End {
    Stop,
    Kill,
    Cut(Tear),
}

/// A life over segments that hold `old`: three rows marked, six more that no
/// flush covers, then `end`. Gives every row sent.
fn over(m: &mut Machine, old: &[u8], end: End) -> Result<Vec<Row>, String> {
    let (d, o) = m.life()?;
    d.old(old.to_vec());
    let j = journal_with(&o, Start { next: NEXT, ..Start::default() }, JD)?;
    let mut r = Rows::from(NEXT);
    let mut all = r.entries(GA, 3, 300);
    write_all(&j, &all, 3)?;
    let mut loose = r.entries(GA, 3, 300);
    loose.extend(r.entries(GB, 3, 300));
    send(&j, loose.clone(), false)?;
    wait_row(&m.path(&format!("e1/journal-1-{NEXT}")), loose[5].chain)?;
    all.extend(loose);
    if matches!(end, End::Kill) {
        d.kill();
    }
    j.stop();
    if let End::Cut(tear) = end {
        d.tear(tear);
        d.power_cut_now(Keep::Nothing);
    }
    Ok(all)
}

/// `.3` and `.5`: whole old rows with lower chain numbers lie where the
/// journal's rows end: of the same groups, their ends where the new rows'
/// are; of a group the life never wrote; and out of step with the new rows.
/// After a clean stop, a kill, a power cut that loses the last round, and
/// one that tears it, boot reads the rows sent up to the end and no old one,
/// and taints nothing; the life after writes over old rows too, and the next
/// boot reads both.
fn old_rows_past_the_end_are_never_read() -> Result<(), String> {
    for (groups, len, shift) in [(&[GA, GB][..], 300, 0), (&[GC][..], 300, 0), (&[GB, GC][..], 77, 7)] {
        let old = old_rows(JD.segment, groups, len, shift);
        for end in [End::Stop, End::Kill, End::Cut(Tear::Lost), End::Cut(Tear::Prefix)] {
            let at = |e: String| format!("{end:?} over rows of {len} bytes, {} groups: {e}", groups.len());
            let mut m = Machine::new();
            let all = over(&mut m, &old, end)?;
            let (d2, o2) = m.life()?;
            let b2 = booted(&o2).map_err(at)?;
            let mut got = rows_of(&b2);
            let right = match end {
                End::Stop | End::Kill => got.len() == 9,
                End::Cut(Tear::Lost) => got.len() == 3,
                End::Cut(_) => (4..9).contains(&got.len()),
            };
            check!(right && got[..] == all[..got.len()], "{}", at(format!("boot read {:?}", chains(&got))));
            d2.old(old.clone());
            let j2 = journal(&o2, b2.start.clone())?;
            let own = Rows::from(b2.start.next).entries(GC, 3, 300);
            write_all(&j2, &own, 3)?;
            j2.stop();
            got.extend(own);
            let (_d3, o3) = m.life()?;
            reads_as(&o3, &got).map_err(at)?;
        }
    }
    Ok(())
}

/// `.16` over old rows: a power cut that leaves a hole in the last round,
/// old rows showing through it, with whole new rows after. As over zeros
/// (SHELL 2.5, "A torn end, or a bad row"), boot cannot tell it from damage:
/// it taints the group of the rows after, and hands out nothing. The old row
/// at the bad row's place names its own group too, though it lost nothing
/// (probes/disk/README.md, "A segment used again").
fn a_hole_over_old_rows_taints() -> Result<(), String> {
    let old = old_rows(JD.segment, &[GA, GC], 300, 0);
    let mut m = Machine::new();
    over(&mut m, &old, End::Cut(Tear::Hole))?;
    let (_d2, o2) = m.life()?;
    let refusal = refused(&o2)?;
    let after = (GB.resource, GB.group);
    check!(matches!(&refusal, Refusal::Tainted { groups, .. } if groups.contains(&after)), "boot: {refusal:?}");
    Ok(())
}

/// What a segment used again still needs, first half (probes/disk/README.md,
/// "A segment used again"): a batch lies under a checksum of its own, so a
/// new row's head over an old batch, in step and torn between the two, reads
/// whole. Boot gives a row nobody wrote. It turns red once boot checks that a
/// batch is its row's own.
fn a_new_head_over_an_old_batch_reads_whole() -> Result<(), String> {
    let old = old_rows(JD.segment, &[GA, GB], 300, 0);
    let mut m = Machine::new();
    let all = over(&mut m, &old, End::Stop)?;
    let seg = m.path(&format!("e1/journal-1-{NEXT}"));
    let at = offset_of(&seg, all[8].chain).ok_or("the last row is not there")? + 40 + 17;
    let mut bytes = fs::read(&seg).unwrap();
    bytes[at..].copy_from_slice(&old[at..]);
    fs::write(&seg, bytes).unwrap();
    let (_d2, o2) = m.life()?;
    let got = rows_of(&booted(&o2)?);
    check!(got.len() == 9 && got[..8] == all[..8], "boot read {:?}", chains(&got));
    check!(got[8] != all[8], "the last row reads as it was sent");
    Ok(())
}

/// What a segment used again still needs, second half: old rows whose chain
/// numbers go on from the last new row, in step, are read as this life's. A
/// life's own segments hold none, since its numbers only rise; one an
/// earlier life left may, where a paused holder wrote late.
fn old_rows_with_the_next_chain_numbers_are_read_on() -> Result<(), String> {
    let mut old = vec![0u8; usize::try_from(HEAD).unwrap()];
    let (mut r, mut offsets) = (Rows::from(NEXT), Offsets::default());
    for row in r.entries(GA, 20, 300) {
        ::io::journal::put(&mut old, &row, &mut offsets);
    }
    let mut m = Machine::new();
    let all = over(&mut m, &old, End::Cut(Tear::Lost))?;
    let (_d2, o2) = m.life()?;
    let got = chains(&rows_of(&booted(&o2)?));
    check!(got.len() == 20 && got.len() > all.len(), "boot read {got:?}");
    Ok(())
}

/// The power-cut sweep over segments that hold whole old rows, a named and
/// empty one among them. The old rows lie out of step with the new, so no cut
/// joins a new head to an old batch.
fn power_cut_at_every_call_over_old_rows() -> Result<(), String> {
    sweep(SMALL, (NEXT, &old_rows(SMALL.segment, &[GB, GA], 60, 7)))
}

/// The power-cut sweep of a life with two spares kept written, each step of
/// their fills among its calls.
fn power_cut_at_every_call_with_written_spares() -> Result<(), String> {
    sweep(Dials { written: 2, ..SMALL }, (1, &[]))
}
