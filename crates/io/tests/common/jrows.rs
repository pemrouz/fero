//! The rows of the journal table and the boot table (spec/SHELL.md 5.3;
//! 2.5). Each row is a dir on a real temporary folder, one or more lives
//! of one machine, each a `FaultDisk` process, its journal fed rows made
//! by hand, then a planted crash, power cut or damage, a boot, and a
//! compare.

use std::fs;
use std::io::Write;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use ::io::boot::Refusal;
use ::io::dir::Opened;
use ::io::journal::{Dials, Journal, Stop};
use kernel::Row;
use wire::file::put_header;
use wire::journal as wj;
use wire::tape::Group;
use wire::Reader;

use super::fault::{FaultDisk, Keep, Op, Tear};
use super::jr::*;
use super::{earlier_start, named, plant, word, Scratch, OLD};
use crate::check;

/// The journal table: rounds, marks, the switch, the maker, a full disk, a
/// failed flush, the look.
pub const JOURNAL_ROWS: &[(&str, super::Row)] = &[
    ("rows_switch_segments_and_read_back", rows_switch_segments_and_read_back),
    ("rounds_keep_buffers_in_order", rounds_keep_buffers_in_order),
    ("a_stop_writes_every_row_it_was_given", a_stop_writes_every_row_it_was_given),
    ("a_mark_covers_only_rows_written_before_its_flush", a_mark_covers_only_rows_written_before_its_flush),
    ("short_write_is_written_again", short_write_is_written_again),
    ("a_cut_row_comes_before_the_entries_it_cuts_for", a_cut_row_comes_before_the_entries_it_cuts_for),
    ("a_named_segment_survives_a_power_cut", a_named_segment_survives_a_power_cut),
    ("failed_flush_condemns_and_posts_no_mark", failed_flush_condemns_and_posts_no_mark),
    ("full_disk_shows_only_at_a_spare", full_disk_shows_only_at_a_spare),
    ("segment_is_named_only_at_full_size", segment_is_named_only_at_full_size),
    ("a_clean_stop_leaves_no_spare", a_clean_stop_leaves_no_spare),
    ("a_mark_needs_the_lock", a_mark_needs_the_lock),
    ("a_live_holder_judged_dead_answers_for_no_row_after_it", a_live_holder_judged_dead_answers_for_no_row_after_it),
    (
        "an_empty_buffer_asking_a_flush_flushes_what_came_before",
        an_empty_buffer_asking_a_flush_flushes_what_came_before,
    ),
    ("a_power_cut_stops_every_process_of_the_machine", a_power_cut_stops_every_process_of_the_machine),
    ("a_torn_prefix_is_cut", a_torn_prefix_is_cut),
    ("a_zeroed_hole_with_rows_after_it_taints", a_zeroed_hole_with_rows_after_it_taints),
    ("rows_that_asked_no_flush_are_flushed_at_a_switch", rows_that_asked_no_flush_are_flushed_at_a_switch),
    (
        "a_renamed_segment_survives_a_power_cut_before_the_next_spare",
        a_renamed_segment_survives_a_power_cut_before_the_next_spare,
    ),
    ("failed_flush_condemns_across_a_power_cut", failed_flush_condemns_across_a_power_cut),
    ("two_threads_rows_take_chain_numbers_as_they_come", two_threads_rows_take_chain_numbers_as_they_come),
    ("two_threads_marks_cover_only_what_was_flushed", two_threads_marks_cover_only_what_was_flushed),
    // The power-cut sweep (SHELL 2.5), the slowest row here.
    ("power_cut_at_every_call", power_cut_at_every_call),
];

/// The boot table: torn ends, ends from names, cut rows, taint, the
/// refusals, crashes between the rename and the first segment, and 7.2's
/// three points.
pub const BOOT_ROWS: &[(&str, super::Row)] = &[
    ("torn_end_is_cut", torn_end_is_cut),
    ("a_bad_row_with_rows_after_it_taints", a_bad_row_with_rows_after_it_taints),
    ("zombie_rows_change_no_size_and_no_read", zombie_rows_change_no_size_and_no_read),
    ("a_hung_start_s_late_segment_is_passed_over", a_hung_start_s_late_segment_is_passed_over),
    ("a_bad_row_taints_every_group_after_it", a_bad_row_taints_every_group_after_it),
    ("cut_rows_keep_the_group_check", cut_rows_keep_the_group_check),
    ("a_file_of_another_version_is_refused", a_file_of_another_version_is_refused),
    ("a_condemned_dir_or_another_dir_s_file_is_refused", a_condemned_dir_or_another_dir_s_file_is_refused),
    ("read_only_flush_survives_a_power_cut", read_only_flush_survives_a_power_cut),
    ("unnamed_folder_ends_at_the_next_folder", unnamed_folder_ends_at_the_next_folder),
    ("a_named_empty_segment_is_passed_over", a_named_empty_segment_is_passed_over),
    (
        "a_segment_whose_first_row_is_not_its_own_is_passed_over",
        a_segment_whose_first_row_is_not_its_own_is_passed_over,
    ),
];

/// The first life of a machine: its process, the dir open, its journal
/// from boot, and its rows from boot's next chain number.
pub fn first(m: &mut Machine) -> Result<(Arc<FaultDisk>, Opened, Journal, Rows), String> {
    let (d, o) = m.life()?;
    let b = booted(&o)?;
    let j = journal(&o, b.start.clone())?;
    Ok((d, o, j, Rows::from(b.start.next)))
}

/// Sends `rows` in buffers of `per`, each marked flush, and waits for the
/// last mark.
pub fn write_all(j: &Journal, rows: &[Row], per: usize) -> Result<Vec<u64>, String> {
    for b in rows.chunks(per) {
        send(j, b.to_vec(), true)?;
    }
    mark(j, rows.last().map_or(0, |r| r.chain))
}

/// The rows a segment file holds from its head on, read strictly until
/// they stop, as chain numbers.
fn chains_in(path: &std::path::Path) -> Vec<u64> {
    let bytes = fs::read(path).unwrap_or_default();
    let mut r = Reader::new(&bytes);
    if r.journal_segment().is_err() {
        return Vec::new();
    }
    let mut out = Vec::new();
    while let Ok(row) = r.log_row() {
        out.push(row.chain);
    }
    out
}

/// Waits until a segment file holds a row of chain `chain`.
pub fn wait_row(path: &std::path::Path, chain: u64) -> Result<(), String> {
    let end = Instant::now() + Duration::from_secs(3);
    while Instant::now() < end {
        if chains_in(path).contains(&chain) {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(1));
    }
    Err(format!("{} never held chain {chain}", path.display()))
}

/// Where a row starts in a segment file, by its chain number.
pub fn offset_of(path: &std::path::Path, chain: u64) -> Option<usize> {
    let bytes = fs::read(path).ok()?;
    let mut r = Reader::new(&bytes);
    r.journal_segment().ok()?;
    loop {
        let at = bytes.len() - usize::try_from(r.left()).ok()?;
        let row = r.log_row().ok()?;
        if row.chain == chain {
            return Some(at);
        }
    }
}

/// Flips one byte of a file.
pub fn flip(path: &std::path::Path, at: usize) {
    let mut b = fs::read(path).unwrap();
    b[at] ^= 0x5a;
    fs::write(path, b).unwrap();
}

/// Boot's rows must be `want`, and its next chain number one past them.
pub fn reads_as(o: &Opened, want: &[Row]) -> Result<(), String> {
    let b = booted(o)?;
    let got = rows_of(&b);
    check!(
        got == want,
        "boot read chains {:?}, not {:?}{}",
        chains(&got),
        chains(want),
        if chains(&got) == chains(want) { " (other bytes)" } else { "" }
    );
    let next = want.last().map_or(1, |r| r.chain + 1);
    check!(b.start.next == next, "boot's next chain number is {}, not {next}", b.start.next);
    Ok(())
}

// ---- the journal table ----

/// Rows of two groups, entries, empty entries, hard states and a cut, in
/// rounds across three segments: every row is marked, read back by the next
/// life whole and in order, in pieces of at most the cap, the last marked.
fn rows_switch_segments_and_read_back() -> Result<(), String> {
    let mut m = Machine::new();
    let (_d, _o, j, mut r) = first(&mut m)?;
    let mut all = Vec::new();
    for k in 0..70 {
        let g = if k % 2 == 0 { GA } else { GB };
        let mut b = r.entries(g, 2, 900);
        if k % 10 == 3 {
            b.push(r.empty(g));
            b.push(r.hard(g, 2));
        }
        if k == 41 {
            b.push(r.cut(GA, 30));
            b.extend(r.entries(GA, 2, 300));
        }
        all.extend(b);
    }
    write_all(&j, &all, 3)?;
    check!(j.waits() < 100, "{} waits", j.waits());
    j.stop();
    let segs: Vec<String> =
        fs::read_dir(m.log()).unwrap().flatten().map(|e| e.file_name().into_string().unwrap()).collect();
    check!(segs.iter().filter(|n| is_seg(n)).count() >= 3, "segments: {segs:?}");
    let (_d2, o2) = m.life()?;
    reads_as(&o2, &all)?;
    let b = booted(&o2)?;
    for p in &b.pieces {
        let bytes: u64 = p.rows.iter().map(|r| r.bytes() - 40).sum();
        check!(bytes <= JD.piece || p.rows.len() == 1, "a piece of {bytes} bytes");
        check!(p.first == p.rows[0].chain && p.last == p.rows.last().unwrap().chain, "a piece's ends");
    }
    check!(b.pieces.iter().filter(|p| p.end).count() == 1 && b.pieces.last().unwrap().end, "the last piece marked");
    Ok(())
}

/// A stop writes every row the journal was given (spec/SHELL.md 2.15):
/// buffers of three segments' size queue behind a flush that the disk
/// holds, the stop comes, the disk lets go, and the next life reads them
/// all. Red before: the round under way ended and the queue went with the
/// thread.
fn a_stop_writes_every_row_it_was_given() -> Result<(), String> {
    let mut m = Machine::new();
    let (d, _o, j, mut r) = first(&mut m)?;
    let mut all = r.entries(GA, 1, 100);
    write_all(&j, &all, 1)?;
    let pause = d.pause(&[Op::SyncData], SEG);
    let b = r.entries(GA, 2, 100);
    send(&j, b.clone(), true)?;
    all.extend(b);
    check!(pause.arrived(), "the flush never came");
    for _ in 0..40 {
        let b = r.entries(GB, 4, 900);
        send(&j, b.clone(), true)?;
        all.extend(b);
    }
    let stopper = thread::spawn(move || j.stop());
    thread::sleep(Duration::from_millis(100));
    pause.go();
    check!(stopper.join().is_ok(), "the stop panicked");
    let (_d2, o2) = m.life()?;
    reads_as(&o2, &all)
}

/// `.1`: buffers that queue while a flush runs go in rounds, in the order
/// they came, one write a round. More than a round's cap queues (about
/// 8 KiB against 4 KiB), so they take more than one round, which `.1`'s off
/// form writes swapped.
fn rounds_keep_buffers_in_order() -> Result<(), String> {
    let mut m = Machine::new();
    let (d, _o, j, mut r) = first(&mut m)?;
    let mut all = r.entries(GA, 1, 100);
    write_all(&j, &all, 1)?;
    let pause = d.pause(&[Op::SyncData], SEG);
    let b1 = r.entries(GA, 2, 100);
    send(&j, b1.clone(), true)?;
    check!(pause.arrived(), "the flush never came");
    let (b2, b3) = (r.entries(GB, 12, 300), r.entries(GA, 12, 300));
    send(&j, b2.clone(), true)?;
    send(&j, b3.clone(), true)?;
    pause.go();
    all.extend(b1.into_iter().chain(b2).chain(b3));
    let last = all.last().unwrap().chain;
    let marks = mark(&j, last)?;
    check!(marks.len() <= 4, "the queued buffers took more than three rounds: {marks:?}");
    j.stop();
    let (_d2, o2) = m.life()?;
    reads_as(&o2, &all)
}

/// Every mark the journal gives until each thread of `want` has a mark at
/// its own number there or past it, or it stops, or 3 s pass.
fn own_marks(j: &Journal, want: &[(u64, u64)]) -> Result<Vec<::io::journal::Mark>, String> {
    let mut marks: Vec<::io::journal::Mark> = Vec::new();
    let end = Instant::now() + Duration::from_secs(3);
    while Instant::now() < end {
        if want.iter().all(|&(t, own)| marks.iter().any(|m| m.thread == t && m.own >= own)) {
            return Ok(marks);
        }
        match j.said() {
            Some(::io::journal::Said::Mark(m)) => marks.push(m),
            Some(::io::journal::Said::Stop(s)) => return Err(format!("the journal stopped ({marks:?}): {s:?}")),
            Some(::io::journal::Said::Free(_)) => {}
            None => thread::sleep(Duration::from_millis(1)),
        }
    }
    Err(format!("no marks reached {want:?}: {marks:?}"))
}

/// `.1`, its second site (spec/SHELL.md 2.15): two kernel threads, each
/// numbering its own rows from 1. One thread's buffer, then the other's,
/// then the first's again, all queued behind a flush: the journal gives
/// their rows chain numbers in the order the buffers came, the next life
/// reads them so, and each mark gives a thread the own number of its last
/// row the stream's mark covers. Red with two threads' buffers given their
/// chain numbers swapped, and with marks that give chain numbers for own
/// ones.
fn two_threads_rows_take_chain_numbers_as_they_come() -> Result<(), String> {
    use ::io::journal::Buffer;
    let mut m = Machine::new();
    let (d, _o, j, _) = first(&mut m)?;
    let (mut t1, mut t2) = (Rows::from(1), Rows::from(1));
    let to = |t: u64, rows: &[Row]| Buffer { thread: t, rows: rows.to_vec(), flush: true, room: 0 };
    let send = |b: Buffer| j.send(b).map_err(|_| "the journal thread is gone".to_string());
    let a0 = t1.entries(GA, 2, 100);
    send(to(1, &a0))?;
    let mut marks = own_marks(&j, &[(1, 2)])?;
    let pause = d.pause(&[Op::SyncData], SEG);
    let a1 = t1.entries(GA, 2, 100);
    send(to(1, &a1))?;
    check!(pause.arrived(), "the flush never came");
    let b = t2.entries(GB, 3, 100);
    let a2 = t1.entries(GA, 1, 100);
    send(to(2, &b))?;
    send(to(1, &a2))?;
    pause.go();
    marks.extend(own_marks(&j, &[(1, 5), (2, 3)])?);
    // The stream: thread 1's four rows, thread 2's three, thread 1's last.
    let came: Vec<(u64, Row)> = [(1, &a0), (1, &a1), (2, &b), (1, &a2)]
        .iter()
        .flat_map(|(t, rows)| rows.iter().map(move |r| (*t, r.clone())))
        .collect();
    let all: Vec<Row> = (1..).zip(&came).map(|(chain, (_, r))| Row { chain, ..r.clone() }).collect();
    for mk in &marks {
        let own = came.iter().take(usize::try_from(mk.chain).unwrap_or(0)).filter(|c| c.0 == mk.thread).count();
        check!(
            mk.own == u64::try_from(own).unwrap_or(0),
            "a mark {mk:?} does not give thread {} the own number of its last row under chain {}",
            mk.thread,
            mk.chain
        );
    }
    j.stop();
    let (_d2, o2) = m.life()?;
    reads_as(&o2, &all)
}

/// `.2` for two threads (spec/SHELL.md 2.15): rows of two threads queued
/// while a flush runs, a round's cap cutting what the first rows leave,
/// then a power cut at the next flush. A mark gives each thread the own
/// number of its last row written before its flush began, so no thread's
/// mark names a row past that flush's: thread 1's mark names only its rows
/// flushed, and thread 2, whose rows all came after, gets none. Red with
/// each thread's own number the last row queued (`.2` off), directly, by
/// the marks that name rows no flush covered, not only by marks that stop.
fn two_threads_marks_cover_only_what_was_flushed() -> Result<(), String> {
    use ::io::journal::{Buffer, Said};
    let mut m = Machine::new();
    let (d, _o, j, _) = first(&mut m)?;
    let (mut t1, mut t2) = (Rows::from(1), Rows::from(1));
    let to = |t: u64, rows: &[Row]| Buffer { thread: t, rows: rows.to_vec(), flush: true, room: 0 };
    let send = |b: Buffer| j.send(b).map_err(|_| "the journal thread is gone".to_string());
    // Rows of 3,000 bytes: the round's cap of 4 KiB takes one a round.
    let a0 = t1.entries(GA, 2, 3000);
    send(to(1, &a0))?;
    own_marks(&j, &[(1, 2)])?;
    let pause = d.pause(&[Op::SyncData], SEG);
    let a1 = t1.entries(GA, 2, 3000);
    send(to(1, &a1))?;
    check!(pause.arrived(), "the flush never came");
    // Queued behind the flush: thread 2's rows and more of thread 1's.
    let b1 = t2.entries(GB, 3, 3000);
    let a2 = t1.entries(GA, 2, 3000);
    send(to(2, &b1))?;
    send(to(1, &a2))?;
    d.cut_at(Op::SyncData, SEG, Keep::Nothing);
    pause.go();
    let mut marks = Vec::new();
    let end = Instant::now() + Duration::from_secs(3);
    while Instant::now() < end {
        match j.said() {
            Some(Said::Mark(mk)) => marks.push(mk),
            Some(Said::Stop(_)) => break,
            Some(Said::Free(_)) => {}
            None => thread::sleep(Duration::from_millis(1)),
        }
    }
    // The flush that ran when the pause came took one round: a0's two rows
    // and a1's first, whose second the round's cap left queued (3,000-byte
    // rows twice make more than 4 KiB), chain 1 to 3. Thread 2's rows, chain
    // 4 to 6 by the order they came, and the rest of thread 1's wait.
    let flushed = u64::try_from(a0.len() + 1).unwrap_or(0);
    for mk in &marks {
        check!(mk.chain <= flushed, "a mark {mk:?} names a row past the flush's, chain {flushed}");
        check!(
            mk.thread == 1 && mk.own <= flushed,
            "a mark {mk:?} gives a thread an own number past its last row flushed"
        );
    }
    check!(
        marks.iter().all(|mk| mk.thread != 2),
        "thread 2's rows were all queued after the flush began, but a mark {marks:?} names them"
    );
    check!(marks.iter().any(|mk| mk.thread == 1 && mk.own == flushed), "thread 1's flushed rows were never marked");
    Ok(())
}

/// `.2`: a mark names only rows written before its flush began: rows that
/// come during a flush wait for the next one, and a power cut before it
/// loses no marked row.
fn a_mark_covers_only_rows_written_before_its_flush() -> Result<(), String> {
    let mut m = Machine::new();
    let (d, _o, j, mut r) = first(&mut m)?;
    let mut kept = r.entries(GA, 2, 100);
    write_all(&j, &kept, 2)?;
    let pause = d.pause(&[Op::SyncData], SEG);
    let b1 = r.entries(GA, 2, 100);
    send(&j, b1.clone(), true)?;
    check!(pause.arrived(), "the flush never came");
    send(&j, r.entries(GB, 3, 100), true)?;
    d.cut_at(Op::SyncData, SEG, Keep::Nothing);
    pause.go();
    let (marks, _) = until(&j, u64::MAX);
    kept.extend(b1);
    let most = marks.iter().max().copied().unwrap_or(0);
    check!(most == kept.last().unwrap().chain, "the marks {marks:?} name rows past the flush's");
    drop(j);
    let (_d2, o2) = m.life()?;
    let b = booted(&o2)?;
    check!(b.start.next > most, "a marked row was lost: boot read to chain {}", b.start.next - 1);
    Ok(())
}

/// A buffer with no rows that asks for a flush flushes the rows handed
/// before it that asked for none: the mark reaches them (a restore waits
/// for it).
fn an_empty_buffer_asking_a_flush_flushes_what_came_before() -> Result<(), String> {
    let mut m = Machine::new();
    let (_d, _o, j, mut r) = first(&mut m)?;
    let rows = r.entries(GA, 3, 100);
    let last = rows.last().unwrap().chain;
    send(&j, rows, false)?;
    wait_row(&m.seg(1, 1), last)?;
    thread::sleep(Duration::from_millis(50));
    let mut said = std::iter::from_fn(|| j.said());
    check!(!said.any(|s| matches!(s, ::io::journal::Said::Mark(_))), "a mark came for rows that asked no flush");
    send(&j, Vec::new(), true)?;
    mark(&j, last)?;
    Ok(())
}

/// `.6`: a short write is written again from where it stopped: the round's
/// rows read back whole.
fn short_write_is_written_again() -> Result<(), String> {
    let mut m = Machine::new();
    let (d, _o, j, mut r) = first(&mut m)?;
    let mut all = r.entries(GA, 1, 100);
    write_all(&j, &all, 1)?;
    d.short_write(SEG, 30);
    let more = r.entries(GA, 3, 200);
    write_all(&j, &more, 3)?;
    all.extend(more);
    let last = r.entries(GB, 2, 100);
    write_all(&j, &last, 2)?;
    all.extend(last);
    j.stop();
    let (_d2, o2) = m.life()?;
    reads_as(&o2, &all)
}

/// `.7`: a cut row goes in before the entries that replace the tail it
/// cuts, its field 1 the last offset through the entry before the cut, so
/// boot's group check holds.
fn a_cut_row_comes_before_the_entries_it_cuts_for() -> Result<(), String> {
    let mut m = Machine::new();
    let (_d, _o, j, mut r) = first(&mut m)?;
    let mut all = r.entries(GA, 3, 100);
    all.push(r.hard(GA, 1));
    write_all(&j, &all, 4)?;
    let mut tail = vec![r.cut(GA, 2)];
    tail.extend(r.entries(GA, 2, 100));
    write_all(&j, &tail, 3)?;
    let cut_chain = tail[0].chain;
    all.extend(tail);
    j.stop();
    let seg = m.seg(1, 1);
    let at = offset_of(&seg, cut_chain).ok_or("the cut row is not there")?;
    let bytes = fs::read(&seg).unwrap();
    let body = &bytes[at + 40..at + 56];
    let (offset, index) =
        (u64::from_le_bytes(body[..8].try_into().unwrap()), u64::from_le_bytes(body[8..].try_into().unwrap()));
    check!((offset, index) == (3, 1), "the cut row keeps offset {offset} and index {index}, not 3 and 1");
    let (_d2, o2) = m.life()?;
    reads_as(&o2, &all)
}

/// `.11`: the segment's folder is flushed after it is made and after it is
/// named, so a power cut keeps the name and its marked rows.
fn a_named_segment_survives_a_power_cut() -> Result<(), String> {
    let mut m = Machine::new();
    let (d, _o, j, mut r) = first(&mut m)?;
    let all = r.entries(GA, 4, 300);
    write_all(&j, &all, 2)?;
    j.stop();
    d.power_cut_now(Keep::Nothing);
    let (_d2, o2) = m.life()?;
    reads_as(&o2, &all)
}

/// `.12`: a failed flush posts no mark, stops the journal `condemned`,
/// leaves `<word>-condemned`, and the next boot refuses the root.
fn failed_flush_condemns_and_posts_no_mark() -> Result<(), String> {
    let mut m = Machine::new();
    let (d, _o, j, mut r) = first(&mut m)?;
    let first_rows = r.entries(GA, 2, 100);
    write_all(&j, &first_rows, 2)?;
    d.fail_flush(SEG);
    let lost = r.entries(GA, 2, 100);
    send(&j, lost.clone(), true)?;
    let (marks, stop) = until(&j, lost.last().unwrap().chain);
    check!(marks.is_empty(), "a mark after the failed flush: {marks:?}");
    check!(matches!(stop, Some(Stop::Condemned(_))), "the journal's stop: {stop:?}");
    check!(m.file(1, "condemned").exists(), "no condemned file");
    j.stop();
    let (_d2, o2) = m.life()?;
    let refusal = refused(&o2)?;
    check!(matches!(refusal, Refusal::Condemned(_)), "boot: {refusal:?}");
    Ok(())
}

/// `.18`: a full disk shows only when the next spare is made: the journal
/// stops `disk-full` with every row it took whole and marked, and no write
/// failed.
fn full_disk_shows_only_at_a_spare() -> Result<(), String> {
    let mut m = Machine::new();
    let (d, o) = m.life()?;
    let b = booted(&o)?;
    d.room(JD.segment + 1000);
    let j = journal(&o, b.start.clone())?;
    let mut r = Rows::from(b.start.next);
    let mut sent = Vec::new();
    let mut stop = None;
    let mut marks = Vec::new();
    for _ in 0..90 {
        let rows = r.entries(GA, 1, 900);
        sent.extend(rows.clone());
        if send(&j, rows, true).is_err() {
            break;
        }
        let (got, s) = until(&j, sent.last().unwrap().chain);
        marks.extend(got);
        if s.is_some() {
            stop = s;
            break;
        }
    }
    check!(matches!(&stop, Some(Stop::Full(f)) if f.name == "disk-full" && f.code == 71), "the stop: {stop:?}");
    drop(j);
    let most = marks.iter().max().copied().unwrap_or(0);
    check!(most > 40, "only {most} rows marked before the disk was full");
    let (_d2, o2) = m.life()?;
    let b2 = booted(&o2)?;
    check!(b2.start.next > most, "a marked row was lost: boot read to {}", b2.start.next - 1);
    Ok(())
}

/// 7.2's point, `.18` and `.11`: every segment's name, from its rename
/// on, names a file of the whole segment size with its head flushed: in
/// the disk's log, each spare is reserved whole and flushed before it is
/// named, its folder flushed after each.
fn segment_is_named_only_at_full_size() -> Result<(), String> {
    let mut m = Machine::new();
    let (d, _o, j, mut r) = first(&mut m)?;
    let all = r.entries(GA, 90, 900);
    write_all(&j, &all, 2)?;
    j.stop();
    let log = d.log();
    let mut named = 0;
    for (k, c) in log.iter().enumerate() {
        if c.op != Op::Rename || !c.path.to_string_lossy().contains("-spare-") {
            continue;
        }
        named += 1;
        let spare = c.path.clone();
        let before = &log[..k];
        let reserved = before.iter().any(|x| x.op == Op::Reserve && x.path == spare);
        let flushed = before.iter().rposition(|x| x.op == Op::SyncAll && x.path == spare);
        let head = before.iter().rposition(|x| x.op == Op::SyncData && x.path == spare);
        check!(reserved && flushed.is_some() && head.is_some(), "{} named before it was made whole", spare.display());
        let folder = spare.parent().unwrap().to_path_buf();
        let synced_after = log[k..].iter().any(|x| x.op == Op::SyncDir && x.path == folder);
        let synced_made = log[flushed.unwrap()..k].iter().any(|x| x.op == Op::SyncDir && x.path == folder);
        check!(synced_after && synced_made, "{}: its folder not flushed after it was made and named", spare.display());
    }
    check!(named >= 2, "{named} segments named");
    for e in fs::read_dir(m.log()).unwrap().flatten() {
        let n = e.file_name().into_string().unwrap();
        if is_seg(&n) || n.contains("-spare-") {
            check!(size(&e.path()) == JD.segment, "{n} is {} bytes", size(&e.path()));
        }
    }
    Ok(())
}

/// A clean stop leaves no spare and no reserve: the maker removes the ones
/// it holds and flushes the folder, so a power cut right after the stop
/// brings none back, and the next life reads every row.
fn a_clean_stop_leaves_no_spare() -> Result<(), String> {
    let mut m = Machine::new();
    let (d, _o, j, mut r) = first(&mut m)?;
    let all = r.entries(GA, 90, 900);
    write_all(&j, &all, 2)?;
    j.stop();
    d.power_cut_now(Keep::Nothing);
    let left: Vec<String> = fs::read_dir(m.log())
        .unwrap()
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n.contains("-spare-") || n.ends_with("-reserve"))
        .collect();
    check!(left.is_empty(), "a clean stop left {left:?}");
    let (_d2, o2) = m.life()?;
    reads_as(&o2, &all)
}

/// The look (`dir-lease.8`, SHELL 2.3 step 4): a flush after another
/// process took the dir over posts no mark, and the journal stops
/// `dir-held`.
fn a_mark_needs_the_lock() -> Result<(), String> {
    let mut m = Machine::new();
    let (_d, _o, j, mut r) = first(&mut m)?;
    write_all(&j, &r.entries(GA, 2, 100), 2)?;
    let other = m.path("lock-other");
    fs::write(&other, "fero-lock 1 pid=9 start=9 boot=b ns=n host=h epoch=2 made=1\n").unwrap();
    fs::rename(&other, m.path("lock")).unwrap();
    let rows = r.entries(GA, 2, 100);
    send(&j, rows.clone(), true)?;
    let (marks, stop) = until(&j, rows.last().unwrap().chain);
    check!(marks.is_empty(), "a mark after the takeover: {marks:?}");
    check!(matches!(&stop, Some(Stop::Held(h)) if h.name == "dir-held"), "the stop: {stop:?}");
    Ok(())
}

/// The look when a live holder is judged dead (`dir-lease.8`): its pid's
/// `/proc` entry reads as gone while it runs, and its touches land an hour
/// behind, so a second life takes the dir over at once. The first life
/// then writes and flushes a round: it posts no mark, so it answers no ask,
/// and its journal stops `dir-held`. A segment is reserved whole
/// (`journal.18`), so the second life may read rows of that round, as rows
/// flushed and never answered before a crash: each row it reads past the
/// rows before its open is one that no mark covers.
fn a_live_holder_judged_dead_answers_for_no_row_after_it() -> Result<(), String> {
    let mut m = Machine::new();
    let (d1, o1, j1, mut r1) = first(&mut m)?;
    let before = r1.entries(GA, 4, 200);
    write_all(&j1, &before, 2)?;
    d1.touches_behind(OLD);
    let lock = m.path("lock");
    let end = Instant::now() + Duration::from_secs(2);
    while fs::metadata(&lock).and_then(|x| x.modified()).is_ok_and(|t| t.elapsed().unwrap_or_default() < OLD / 2) {
        check!(Instant::now() < end, "the first life never touched its lock");
        thread::sleep(Duration::from_millis(1));
    }
    m.world.kill(o1.life.lease().record().who.pid);
    let d2 = m.next();
    let o2 = super::open(&d2, &m.dir).map_err(|e| format!("the second life: {e}"))?;
    let held = fs::read_to_string(&lock).unwrap_or_default();
    check!(held == o2.life.lease().record_line(), "the lock holds {held:?}");
    let after = r1.entries(GA, 3, 200);
    send(&j1, after.clone(), true)?;
    let (marks, stop) = until(&j1, after.last().unwrap().chain);
    check!(marks.is_empty(), "a mark after the takeover: {marks:?}");
    check!(matches!(&stop, Some(Stop::Held(h)) if h.name == "dir-held"), "the stop: {stop:?}");
    let got = rows_of(&booted(&o2)?);
    let past = got.get(before.len()..).unwrap_or_default();
    check!(
        got.starts_with(&before) && after.starts_with(past),
        "the second life read chains {:?}, not {:?} and some of {:?}",
        chains(&got),
        chains(&before),
        chains(&after)
    );
    Ok(())
}

/// A power cut that falls on one process's call stops every process of the
/// machine. The first life's lease thread still runs while the second life
/// opens; the cut lands on that thread's next call while the second life's
/// open waits before its record. The open then fails as a crashed
/// process, and a third life boots every marked row.
fn a_power_cut_stops_every_process_of_the_machine() -> Result<(), String> {
    let mut m = Machine::new();
    let (d1, o1, j, mut r) = first(&mut m)?;
    let rows = r.entries(GA, 3, 100);
    write_all(&j, &rows, 3)?;
    j.stop();
    // The lease thread waits in a touch until the second open is there, so
    // its next call is the cut's: planted with the thread free, the cut
    // could come before the open reached its record.
    let touch = d1.pause(&[Op::SetModified], "*");
    check!(touch.arrived(), "the first life's lease thread made no touch");
    let d2 = m.process();
    let pause = d2.pause(&[Op::CreateNew], "*.new");
    let (d, dir) = (Arc::clone(&d2), Arc::clone(&m.dir));
    let opening = thread::spawn(move || super::open(&d, &dir).map(|_| ()).map_err(|e| e.to_string()));
    check!(pause.arrived(), "the second open never came to its record");
    let next = d1.calls();
    d1.cut_at_call(next, Keep::Nothing);
    touch.go();
    let end = Instant::now() + Duration::from_secs(3);
    while d1.calls() <= next && Instant::now() < end {
        thread::sleep(Duration::from_millis(1));
    }
    check!(d1.calls() > next, "the first life's lease thread made no call");
    pause.go();
    let opened = opening.join().map_err(|_| "the second open panicked".to_string())?;
    check!(
        matches!(&opened, Err(e) if e.contains("a planted crash")),
        "the second open, cut by the first life's call: {opened:?}"
    );
    drop(o1);
    let (_d3, o3) = m.life()?;
    reads_as(&o3, &rows)
}

/// Rows of `g` no flush covers, after three marked ones, waited for in
/// the first segment; then the journal stops and the power is cut with
/// `tear`. Gives every row sent, the marked ones first.
pub fn unflushed_then_cut(m: &mut Machine, loose: &[(Group, usize)], tear: Tear) -> Result<Vec<Row>, String> {
    let (d, _o, j, mut r) = first(m)?;
    let mut all = r.entries(GA, 3, 300);
    write_all(&j, &all, 3)?;
    let mut rows = Vec::new();
    for &(g, n) in loose {
        rows.extend(r.entries(g, n, 300));
    }
    send(&j, rows.clone(), false)?;
    wait_row(&m.seg(1, 1), rows.last().map_or(0, |r| r.chain))?;
    j.stop();
    d.tear(tear);
    d.power_cut_now(Keep::Nothing);
    all.extend(rows);
    Ok(all)
}

/// The crash model, `.5`: a power cut that keeps a torn prefix of the rows
/// no flush covered. Boot reads every marked row and the whole rows of the
/// prefix, and cuts at the torn row.
fn a_torn_prefix_is_cut() -> Result<(), String> {
    let mut m = Machine::new();
    let all = unflushed_then_cut(&mut m, &[(GB, 5)], Tear::Prefix)?;
    let (_d2, o2) = m.life()?;
    let got = rows_of(&booted(&o2)?);
    check!(
        got.len() > 3 && got.len() < all.len() && got[..] == all[..got.len()],
        "boot read chains {:?} of {:?}",
        chains(&got),
        chains(&all)
    );
    Ok(())
}

/// The crash model's cost, `.16`: a power cut that leaves a zeroed hole
/// inside the rows no flush covered, with whole rows after it. The bytes
/// cannot say no flush covered those rows, so boot taints, naming the
/// group of the rows after the hole, though no marked row is lost.
fn a_zeroed_hole_with_rows_after_it_taints() -> Result<(), String> {
    let mut m = Machine::new();
    unflushed_then_cut(&mut m, &[(GA, 3), (GB, 3)], Tear::Hole)?;
    let (_d2, o2) = m.life()?;
    let refusal = refused(&o2)?;
    let after = (GB.resource, GB.group);
    check!(matches!(&refusal, Refusal::Tainted { groups, .. } if groups.contains(&after)), "boot: {refusal:?}");
    Ok(())
}

/// Rows that asked no flush, in the old segment when the journal switches,
/// are flushed before its first write into the new one, so the new
/// segment's mark covers them. Rows of 1,057 bytes: after the 48th less
/// than the margin is left; rows 47 and 48 ask no flush, rows 49 and 50
/// one, in the new segment. After their mark, a power cut; boot reads every
/// row.
fn rows_that_asked_no_flush_are_flushed_at_a_switch() -> Result<(), String> {
    let mut m = Machine::new();
    let (d, _o, j, mut r) = first(&mut m)?;
    let mut all = r.entries(GA, 46, 1000);
    write_all(&j, &all, 2)?;
    let loose = r.entries(GB, 2, 1000);
    send(&j, loose.clone(), false)?;
    wait_row(&m.seg(1, 1), loose.last().map_or(0, |r| r.chain))?;
    let after = r.entries(GA, 2, 1000);
    all.extend(loose);
    all.extend(after.clone());
    write_all(&j, &after, 2)?;
    check!(m.seg(1, 49).exists(), "rows 49 and 50 are not in a segment of their own");
    j.stop();
    d.power_cut_now(Keep::Nothing);
    let (_d2, o2) = m.life()?;
    reads_as(&o2, &all)
}

/// `.11`: the folder is flushed right after a segment's rename, not only by
/// the next spare's make. The maker waits before it makes the spare after
/// segment 49's, so the rename's own flush is the only one after it; rows
/// are marked in segment 49, then the power is cut. Boot reads them.
fn a_renamed_segment_survives_a_power_cut_before_the_next_spare() -> Result<(), String> {
    let mut m = Machine::new();
    let (d, _o, j, mut r) = first(&mut m)?;
    let pause = d.pause(&[Op::CreateNew], &named(m.words[0], "spare-3"));
    let all = r.entries(GA, 52, 1000);
    write_all(&j, &all, 2)?;
    check!(m.seg(1, 49).exists(), "segment 49 was never named");
    check!(pause.arrived(), "the maker never came to its next spare");
    d.power_cut_now(Keep::Nothing);
    pause.go();
    drop(j);
    let (_d2, o2) = m.life()?;
    reads_as(&o2, &all)
}

/// `.12`: `<word>-condemned` is made, flushed and its folder flushed, so a
/// power cut after a failed flush still leaves the root refused.
fn failed_flush_condemns_across_a_power_cut() -> Result<(), String> {
    let mut m = Machine::new();
    let (d, _o, j, mut r) = first(&mut m)?;
    write_all(&j, &r.entries(GA, 2, 100), 2)?;
    d.fail_flush(SEG);
    let lost = r.entries(GA, 2, 100);
    send(&j, lost.clone(), true)?;
    let (_, stop) = until(&j, lost.last().map_or(0, |r| r.chain));
    check!(matches!(stop, Some(Stop::Condemned(_))), "the journal's stop: {stop:?}");
    d.power_cut_now(Keep::Nothing);
    drop(j);
    let (_d2, o2) = m.life()?;
    let refusal = refused(&o2)?;
    check!(matches!(refusal, Refusal::Condemned(_)), "boot: {refusal:?}");
    Ok(())
}

// ---- the boot table ----

/// `.5`: a torn row at the very end of the newest segment is cut: boot
/// reads to the last whole row, and the next life's chain starts at the
/// torn row's.
fn torn_end_is_cut() -> Result<(), String> {
    let mut m = Machine::new();
    let (_d, _o, j, mut r) = first(&mut m)?;
    let all = r.entries(GA, 5, 200);
    write_all(&j, &all, 5)?;
    j.stop();
    let seg = m.seg(1, 1);
    let at = offset_of(&seg, all.last().unwrap().chain).unwrap() + 40 + 17 + 200;
    let mut torn = Vec::new();
    ::io::journal::put(&mut torn, &r.entries(GA, 1, 200)[0], &mut ::io::journal::Offsets::default());
    let mut bytes = fs::read(&seg).unwrap();
    bytes[at..at + 90].copy_from_slice(&torn[..90]);
    fs::write(&seg, bytes).unwrap();
    let (_d2, o2) = m.life()?;
    reads_as(&o2, &all)
}

/// `.3` and `.16`: a bad row inside the newest segment, with whole rows
/// after it that a flush covered, is never cut and never skipped: the look
/// past it finds the rows after it, and boot taints the bad row's group
/// and every group with a row after it.
fn a_bad_row_with_rows_after_it_taints() -> Result<(), String> {
    let mut m = Machine::new();
    let (_d, _o, j, mut r) = first(&mut m)?;
    let mut all = r.entries(GA, 5, 200);
    all.extend(r.entries(GB, 5, 200));
    write_all(&j, &all, 5)?;
    j.stop();
    let seg = m.seg(1, 1);
    flip(&seg, offset_of(&seg, all[2].chain).unwrap() + 42);
    let (_d2, o2) = m.life()?;
    let refusal = refused(&o2)?;
    let want = vec![(GA.resource, GA.group), (GB.resource, GB.group)];
    check!(matches!(&refusal, Refusal::Tainted { groups, .. } if *groups == want), "boot: {refusal:?}");
    // The name the start passes on (V5-59, SHELL 2.14): `group-tainted`, 130.
    let named = refusal.named();
    check!(
        (named.name, named.code) == ("group-tainted", 130) && named.to_string().starts_with("group-tainted (130): "),
        "named: {named}"
    );
    Ok(())
}

/// `.4` and 7.2's point: a paused holder that wakes writes rows into its
/// segment after the next life's open; the segment's size does not move,
/// and the third life reads that start only to the second life's first
/// chain number.
fn zombie_rows_change_no_size_and_no_read() -> Result<(), String> {
    let mut m = Machine::new();
    let (_d1, _o1, j1, mut r1) = first(&mut m)?;
    let mut all = r1.entries(GA, 10, 200);
    write_all(&j1, &all, 5)?;
    let (_d2, o2) = m.life()?;
    let b2 = booted(&o2)?;
    check!(rows_of(&b2) == all, "the second life read {:?}", chains(&rows_of(&b2)));
    let seg = m.seg(1, 1);
    let before = size(&seg);
    let zombie = r1.entries(GB, 3, 200);
    send(&j1, zombie.clone(), false)?;
    wait_row(&seg, zombie.last().unwrap().chain)?;
    check!(size(&seg) == before, "the zombie moved the segment's size from {before} to {}", size(&seg));
    let j2 = journal(&o2, b2.start.clone())?;
    let mut r2 = Rows::from(b2.start.next);
    let own = r2.entries(GC, 5, 200);
    write_all(&j2, &own, 5)?;
    j2.stop();
    drop(j1);
    all.extend(own);
    let (_d3, o3) = m.life()?;
    reads_as(&o3, &all)
}

/// `.4`, spec/DISK.md 2.1: a hung start that wakes may also name a new
/// segment of its own, past where the next start's rows begin, beside the
/// rows it adds to the one it had. Every name stays in `data/#log/`, so the
/// third life sees both; it ends the hung start at the second's first chain
/// number and passes over that start's later segment, so no row of it is
/// read twice.
fn a_hung_start_s_late_segment_is_passed_over() -> Result<(), String> {
    let mut m = Machine::new();
    let (_d1, o1, j1, mut r1) = first(&mut m)?;
    let mut all = r1.entries(GA, 10, 200);
    write_all(&j1, &all, 5)?;
    let (_d2, o2) = m.life()?;
    let b2 = booted(&o2)?;
    // The hung start wakes: rows into its segment, and a later segment.
    let zombie = r1.entries(GB, 3, 200);
    send(&j1, zombie.clone(), false)?;
    wait_row(&m.seg(1, 1), zombie.last().unwrap().chain)?;
    let late = b2.start.next + 5;
    let mut seg = Vec::new();
    let header = wire::file::Header { epoch: m.words[0], member: o1.life.member() };
    wj::put_segment(&mut seg, &wj::Segment { header, first: late, reserve: false });
    let mut offsets = ::io::journal::Offsets::default();
    for row in Rows::from(late).entries(GB, 2, 200) {
        ::io::journal::put(&mut seg, &row, &mut offsets);
    }
    fs::write(m.seg(1, late), seg).unwrap();
    let j2 = journal(&o2, b2.start.clone())?;
    let own = Rows::from(b2.start.next).entries(GC, 5, 200);
    write_all(&j2, &own, 5)?;
    j2.stop();
    drop(j1);
    all.extend(own);
    let (_d3, o3) = m.life()?;
    reads_as(&o3, &all)
}

/// `.16`: a row that cannot be read inside a segment that has an end
/// taints every group with a row after it, its own too, even a group whose
/// own log still chains; boot refuses.
fn a_bad_row_taints_every_group_after_it() -> Result<(), String> {
    let mut m = Machine::new();
    let (_d, _o, j, mut r) = first(&mut m)?;
    // Rows of 1,057 bytes, three a round: the 48th leaves less than the
    // margin, so group C's rows, from chain 49, go in the second segment.
    let mut all = r.entries(GA, 48, 1000);
    all.extend(r.entries(GC, 6, 1000));
    write_all(&j, &all, 3)?;
    j.stop();
    check!(m.seg(1, 49).exists(), "group C's rows are not in a segment of their own");
    let seg = m.seg(1, 1);
    flip(&seg, offset_of(&seg, all[10].chain).unwrap() + 45);
    let (_d2, o2) = m.life()?;
    let refusal = refused(&o2)?;
    let want = vec![(GA.resource, GA.group), (GC.resource, GC.group)];
    check!(matches!(&refusal, Refusal::Tainted { groups, .. } if *groups == want), "boot: {refusal:?}");
    Ok(())
}

/// `.8`: boot runs each group's log through its cut rows: a cut and the
/// entries that replace the tail read as one log.
fn cut_rows_keep_the_group_check() -> Result<(), String> {
    let mut m = Machine::new();
    let (_d, _o, j, mut r) = first(&mut m)?;
    let mut all = r.entries(GA, 4, 100);
    all.extend(r.entries(GB, 2, 100));
    all.push(r.cut(GA, 3));
    all.extend(r.entries(GA, 3, 100));
    all.push(r.cut(GA, 6));
    all.push(r.empty(GA));
    write_all(&j, &all, 3)?;
    j.stop();
    let (_d2, o2) = m.life()?;
    reads_as(&o2, &all)
}

/// `.17`: a segment whose header reads whole but names a version boot
/// cannot read refuses the root, naming the file: format version 1, whose
/// records' ends had no length (SHAPES 6.6, 5.2 field 15), and 2, whose
/// header named the lock's epoch and the old dir's member id
/// (spec/DISK.md 3).
fn a_file_of_another_version_is_refused() -> Result<(), String> {
    const M: [u8; 16] = [3; 16];
    for version in [1, 2] {
        let mut m = Machine::new();
        earlier_start(&m.dir, word(3), 3, M, &[]);
        let mut head = Vec::new();
        put_header(&mut head, wj::FILE_KIND, version, &wire::file::Header { epoch: word(3), member: M });
        head.extend_from_slice(&[0u8; 64]);
        let file = named(word(3), "1");
        fs::write(m.log().join(&file), head).unwrap();
        let (_d, o) = m.life()?;
        let refusal = refused(&o)?;
        check!(
            matches!(&refusal, Refusal::Version(p) if p.ends_with(&format!("data/#log/{file}"))),
            "version {version}: {refusal:?}"
        );
    }
    Ok(())
}

/// A start's `<word>-condemned` refuses the root, and so does a segment of
/// another root (SHAPES 6.2 field 6).
fn a_condemned_dir_or_another_dir_s_file_is_refused() -> Result<(), String> {
    const M: [u8; 16] = [3; 16];
    let mut m = Machine::new();
    earlier_start(&m.dir, word(2), 2, M, &[]);
    fs::write(m.log().join(named(word(2), "condemned")), b"").unwrap();
    earlier_start(&m.dir, word(3), 3, M, &[]);
    let (_d, o) = m.life()?;
    let refusal = refused(&o)?;
    let condemned = named(word(2), "condemned");
    check!(matches!(&refusal, Refusal::Condemned(p) if p.contains(&condemned)), "condemned: {refusal:?}");
    let mut m = Machine::new();
    earlier_start(&m.dir, word(3), 3, M, &[]);
    let mut seg = Vec::new();
    wj::put_segment(
        &mut seg,
        &wj::Segment { header: wire::file::Header { epoch: word(3), member: [4; 16] }, first: 1, reserve: false },
    );
    fs::write(m.log().join(named(word(3), "1")), seg).unwrap();
    let (_d, o) = m.life()?;
    let refusal = refused(&o)?;
    check!(matches!(&refusal, Refusal::Condemned(p) if p.contains("another dir")), "another root: {refusal:?}");
    let _ = (plant, OLD, Scratch::new);
    Ok(())
}

/// Whether a name of `data/#log/` is a segment's: `<word>-<chain>`.
fn is_seg(name: &str) -> bool {
    name.get(16..)
        .and_then(|r| r.strip_prefix('-'))
        .is_some_and(|c| !c.is_empty() && c.bytes().all(|b| b.is_ascii_digit()))
}

/// 7.2's point: rows a life wrote and never flushed, read by the next
/// life's boot, survive the machine's power cut after it, since boot
/// flushes each segment it read through its read-only handle. With no
/// boot between, the same cut loses them.
fn read_only_flush_survives_a_power_cut() -> Result<(), String> {
    for boot_between in [true, false] {
        let mut m = Machine::new();
        let (d1, _o, j, mut r) = first(&mut m)?;
        let all = r.entries(GA, 6, 300);
        send(&j, all.clone(), false)?;
        wait_row(&m.seg(1, 1), all.last().unwrap().chain)?;
        j.stop();
        let want: Vec<Row> = if boot_between {
            let (d2, o2) = m.life()?;
            reads_as(&o2, &all)?;
            d2.power_cut_now(Keep::Nothing);
            all.clone()
        } else {
            d1.power_cut_now(Keep::Nothing);
            Vec::new()
        };
        let (_d3, o3) = m.life()?;
        reads_as(&o3, &want).map_err(|e| format!("boot between {boot_between}: {e}"))?;
    }
    Ok(())
}

/// 7.2's point: a life that crashes after the lock and before its record
/// leaves no file. The start before it is read by the next life to its
/// chain's end, rows a paused holder added meanwhile among them, and by the
/// life after that only to the next start's first chain number: rows the
/// holder added later are never read.
fn unnamed_folder_ends_at_the_next_folder() -> Result<(), String> {
    let mut m = Machine::new();
    let (_d1, _o1, j1, mut r1) = first(&mut m)?;
    let mut all = r1.entries(GA, 10, 200);
    write_all(&j1, &all, 5)?;
    // The second life crashes before its record.
    let d2 = m.process();
    d2.crash_at(Op::CreateNew, "*.new");
    check!(super::open(&d2, &m.dir).is_err(), "the second life opened");
    // The paused holder wakes: two rows into its segment.
    let seg = m.seg(1, 1);
    let woke = r1.entries(GB, 2, 200);
    send(&j1, woke.clone(), false)?;
    wait_row(&seg, woke.last().unwrap().chain)?;
    all.extend(woke);
    let (_d3, o3) = m.life()?;
    let b3 = booted(&o3)?;
    check!(rows_of(&b3) == all, "the third life read {:?}", chains(&rows_of(&b3)));
    // The holder adds two more after the third life read its folder.
    let later = r1.entries(GB, 2, 200);
    send(&j1, later.clone(), false)?;
    wait_row(&seg, later.last().unwrap().chain)?;
    let j3 = journal(&o3, b3.start.clone())?;
    let own = Rows::from(b3.start.next).entries(GC, 3, 200);
    write_all(&j3, &own, 3)?;
    j3.stop();
    drop(j1);
    all.extend(own);
    let (_d4, o4) = m.life()?;
    reads_as(&o4, &all)
}

/// A segment named while the last round of the one before was flushed,
/// and no row written into it, is passed over: the next life's chain
/// starts at its N, and the life after reads both folders whole.
fn a_named_empty_segment_is_passed_over() -> Result<(), String> {
    let mut m = Machine::new();
    let (_d, _o, j, mut r) = first(&mut m)?;
    // Rows of 1,057 bytes, two a round: after the 48th, less than the
    // margin is left, and the journal asks for segment 49, into which no
    // row goes.
    let mut all = r.entries(GA, 48, 1000);
    write_all(&j, &all, 2)?;
    let n = all.last().unwrap().chain + 1;
    let named = m.seg(1, n);
    let end = Instant::now() + Duration::from_secs(3);
    while !named.exists() && Instant::now() < end {
        thread::sleep(Duration::from_millis(1));
    }
    check!(named.exists(), "segment {n} was never named");
    j.stop();
    let (_d2, o2) = m.life()?;
    let b2 = booted(&o2)?;
    check!(b2.start.next == n, "the next chain number is {}, not {n}", b2.start.next);
    let j2 = journal(&o2, b2.start.clone())?;
    let own = Rows::from(n).entries(GB, 3, 200);
    write_all(&j2, &own, 3)?;
    j2.stop();
    all.extend(own);
    let (_d3, o3) = m.life()?;
    reads_as(&o3, &all)
}

/// A trailing segment is passed over when its first row does not read with
/// its own first chain number, not only when no row reads there. Segment
/// 1's last row is lost (a torn tail), and segment 49, named, holds at its
/// start a whole row of chain 1. Boot passes over segment 49 and cuts
/// segment 1's torn tail; were the chain number not checked, segment 1
/// would end at 48 and boot would taint.
fn a_segment_whose_first_row_is_not_its_own_is_passed_over() -> Result<(), String> {
    let mut m = Machine::new();
    let (_d, _o, j, mut r) = first(&mut m)?;
    let all = r.entries(GA, 48, 1000);
    write_all(&j, &all, 2)?;
    let named = m.seg(1, 49);
    let end = Instant::now() + Duration::from_secs(3);
    while !named.exists() && Instant::now() < end {
        thread::sleep(Duration::from_millis(1));
    }
    j.stop();
    check!(named.exists(), "segment 49 was never named");
    let seg = m.seg(1, 1);
    let mut bytes = fs::read(&seg).unwrap();
    let first_row = offset_of(&seg, 1).ok_or("row 1 is not there")?;
    let last_row = offset_of(&seg, 48).ok_or("row 48 is not there")?;
    let stale = bytes[first_row..offset_of(&seg, 2).ok_or("row 2 is not there")?].to_vec();
    bytes[last_row..].fill(0);
    fs::write(&seg, bytes).unwrap();
    let mut next = fs::read(&named).unwrap();
    let head = usize::try_from(::io::segment::HEAD).unwrap();
    next[head..head + stale.len()].copy_from_slice(&stale);
    fs::write(&named, next).unwrap();
    let (_d2, o2) = m.life()?;
    reads_as(&o2, &all[..47])
}

// ---- the power-cut sweep ----

/// The sweep's small dials: segments of 1 KiB, a margin of 384 bytes,
/// rounds of 256, rows of 128 at most, pieces of 256.
const SMALL: Dials = Dials { segment: 1 << 10, margin: 384, cap: 256, row: 128, piece: 256 };

/// One run of the sweep's first life: what it sent, the highest mark it
/// was given, and its calls from its journal's start to its stop.
struct Sent {
    rows: Vec<Row>,
    most: u64,
    calls: u64,
}

/// Where a run's cut falls: a call by its number from the journal's
/// start, before it or just after, what it keeps of the changes of names,
/// and what it leaves of bytes not flushed.
#[derive(Clone, Copy, Debug)]
struct At {
    call: u64,
    after: bool,
    keep: Keep,
    tear: Tear,
}

/// Waits until `chain` is in one of the folder's segments, a mark reaches
/// it, or the journal stops or the disk goes down; the marks come into
/// `marks`. False when the journal stopped or the disk went down.
fn landed(j: &Journal, d: &FaultDisk, folder: &std::path::Path, chain: u64, marks: &mut Vec<u64>) -> bool {
    let end = Instant::now() + Duration::from_secs(3);
    while Instant::now() < end {
        loop {
            match j.said() {
                Some(::io::journal::Said::Mark(m)) => marks.push(chain_of(&m)),
                Some(::io::journal::Said::Stop(_)) => return false,
                Some(::io::journal::Said::Free(_)) => {}
                None => break,
            }
        }
        if d.down() {
            return false;
        }
        if marks.last().is_some_and(|&m| m >= chain) {
            return true;
        }
        let names = fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path());
        let seg = |p: &std::path::PathBuf| p.file_name().and_then(|n| n.to_str()).is_some_and(is_seg);
        if names.filter(seg).any(|p| chains_in(&p).contains(&chain)) {
            return true;
        }
        thread::sleep(Duration::from_micros(200));
    }
    false
}

/// The sweep's first life: rows of two groups, entries and hard states, in
/// buffers that ask a flush and buffers that ask none, each flushed
/// buffer's mark awaited and each other buffer's rows awaited in a segment
/// before the next is sent, across several segment switches, some right
/// after buffers that asked no flush. With `at`, the power is cut there; a
/// cut that has not come by the stop is taken back.
fn sweep_life(m: &mut Machine, at: Option<At>) -> Result<Sent, String> {
    let (d, o) = m.life()?;
    let b = booted(&o)?;
    let look = o.life.look();
    let start = d.calls();
    if let Some(a) = at {
        d.tear(a.tear);
        if a.after {
            d.cut_after_call(start + a.call, a.keep);
        } else {
            d.cut_at_call(start + a.call, a.keep);
        }
    }
    let j = Journal::start(o.life.files(), look, b.start.clone(), SMALL).map_err(|e| format!("the journal: {e}"))?;
    let mut r = Rows::from(b.start.next);
    let (mut rows, mut marks) = (Vec::new(), Vec::new());
    let folder = m.log();
    for k in 0..24u64 {
        let g = if k % 2 == 0 { GA } else { GB };
        let mut buffer = r.entries(g, usize::try_from(1 + k % 2).unwrap_or(1), 60);
        if k % 5 == 2 {
            buffer.push(r.hard(g, 1));
        }
        let flush = k % 3 != 1;
        let last = buffer.last().map_or(0, |r| r.chain);
        rows.extend(buffer.iter().cloned());
        if j.send(::io::journal::Buffer { thread: 0, rows: buffer, flush, room: 0 }).is_err() {
            break;
        }
        let ok = if flush {
            let (got, stop) = until(&j, last);
            marks.extend(got);
            stop.is_none() && !d.down()
        } else {
            landed(&j, &d, &folder, last, &mut marks)
        };
        if !ok {
            break;
        }
    }
    j.stop();
    let calls = d.calls() - start;
    d.clear_cut();
    drop(o);
    Ok(Sent { rows, most: marks.iter().max().copied().unwrap_or(0), calls })
}

/// The power-cut sweep (SHELL 2.5): the power cut before and after each
/// call of the sweep's first life, from its journal's start to its stop,
/// each once losing every change of a name no folder flush covered and
/// once keeping the removals, and after each with a torn prefix. Each
/// second life opens and boots, reads every row up to the highest mark,
/// byte for byte, and reads only a prefix of the rows sent.
fn power_cut_at_every_call() -> Result<(), String> {
    let calls = sweep_life(&mut Machine::new(), None)?.calls;
    let mut red = Vec::new();
    let mut runs = 0;
    for call in 0..calls {
        for (after, keep, tear) in [
            (false, Keep::Nothing, Tear::Lost),
            (false, Keep::Removals, Tear::Lost),
            (true, Keep::Nothing, Tear::Lost),
            (true, Keep::Removals, Tear::Lost),
            (true, Keep::Nothing, Tear::Prefix),
        ] {
            let at = At { call, after, keep, tear };
            let mut m = Machine::new();
            runs += 1;
            let sent = sweep_life(&mut m, Some(at))?;
            let (_d2, o2) = m.life().map_err(|e| format!("{at:?}: {e}"))?;
            let got = match boot_of(&o2) {
                Ok(b) => rows_of(&b),
                Err(e) => {
                    red.push(format!("{at:?}: boot: {e:?} (mark {})", sent.most));
                    continue;
                }
            };
            let prefix = got.len() <= sent.rows.len() && got[..] == sent.rows[..got.len()];
            let marked = got.last().map_or(0, |r| r.chain) >= sent.most;
            if !prefix || !marked {
                red.push(format!("{at:?}: read chains {:?}, the mark at {}", chains(&got), sent.most));
            }
        }
    }
    if std::env::var_os("IO_SWEEP_SHOW").is_some() {
        // Shown on request: how many calls and runs, and how many red.
        let _ = writeln!(std::io::stderr(), "sweep: {calls} calls, {runs} runs, {} red", red.len());
    }
    check!(
        runs > 0 && red.is_empty(),
        "{} of {runs} runs red:\n{}",
        red.len(),
        red.iter().take(8).cloned().collect::<Vec<_>>().join("\n")
    );
    Ok(())
}
