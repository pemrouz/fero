//! The journal's half of a full disk (spec/HEAL.md 2.11, "Node's and
//! `io`'s half, as built"): the free space it posts each thread, and the
//! reserve its segment maker keeps.
//!
//! - A round that flushes posts the free space ahead of its marks: the
//!   room planted, the unwritten room of the segment, the spare's room;
//!   the rows written since; the reserve's size; one thread.
//! - A round on a steady disk posts nothing; space freed while nothing is
//!   written is posted alone within the idle read's time.
//! - The maker keeps a reserve at the segment's size (`journal.13`), and
//!   opens it, marked (`.14`), only when no spare can be made; with
//!   neither the journal stops `disk-full`, every marked row kept.

use std::thread;
use std::time::{Duration, Instant};

use ::io::journal::{Free, Journal, Said};
use ::io::segment::HEAD;
use kernel::Row;
use wire::file::HEADER;

use super::jr::*;
use super::jrows::first;
use crate::check;

/// The table.
pub const SPACE_ROWS: &[(&str, super::Row)] = &[
    ("a_flushing_round_posts_free_space_before_its_marks", a_flushing_round_posts_free_space_before_its_marks),
    ("the_reserve_is_opened_when_no_spare_can_be_made", the_reserve_is_opened_when_no_spare_can_be_made),
];

/// The room a row plants, past every line of the tables' dials.
const ROOM: u64 = 50 << 20;

/// Waits for each of `names` in this life's folder.
fn made(m: &Machine, names: &[&str]) -> Result<(), String> {
    let end = Instant::now() + Duration::from_secs(3);
    while !names.iter().all(|n| m.path(&format!("e1/{n}")).exists()) {
        check!(Instant::now() < end, "the maker never made {names:?}");
        thread::sleep(Duration::from_millis(1));
    }
    Ok(())
}

/// What the journal gives until a mark reaches `chain`, in order, or
/// until `free` posts with no mark, if `chain` is 0; for 3 s at most.
fn said(j: &Journal, chain: u64, free: usize) -> Vec<Said> {
    let mut out = Vec::new();
    let end = Instant::now() + Duration::from_secs(3);
    while Instant::now() < end {
        match j.said() {
            Some(s) => {
                let done = match &s {
                    Said::Mark(m) => chain != 0 && m.chain >= chain,
                    Said::Free(_) => chain == 0 && out.len() + 1 == free,
                    Said::Stop(_) => true,
                };
                out.push(s);
                if done {
                    return out;
                }
            }
            None => thread::sleep(Duration::from_millis(1)),
        }
    }
    out
}

/// The posts in `said`.
fn posts(said: &[Said]) -> Vec<Free> {
    said.iter().filter_map(|s| if let Said::Free(f) = s { Some(*f) } else { None }).collect()
}

fn a_flushing_round_posts_free_space_before_its_marks() -> Result<(), String> {
    let mut m = Machine::new();
    let (d, _o, j, mut r) = first(&mut m)?;
    // The spare and the reserve made: from here no file grows.
    made(&m, &["spare-1-2", "reserve-1"])?;
    d.room(ROOM);
    let rows = r.entries(GA, 3, 100);
    let bytes: u64 = rows.iter().map(Row::bytes).sum();
    let last = rows[2].chain;
    send(&j, rows, true)?;
    let got = said(&j, last, 0);
    let at = got.iter().position(|s| matches!(s, Said::Mark(m) if m.chain >= last));
    check!(at.is_some(), "no mark: {got:?}");
    let Some(Said::Free(f)) = at.and_then(|k| k.checked_sub(1)).map(|k| &got[k]) else {
        return Err(format!("no post right before the round's mark: {got:?}"));
    };
    // The segment's room and the spare's, each its size less its head.
    let room = 2 * (JD.segment - HEAD);
    let want = Free { free: ROOM + room - bytes, written: bytes, reserve: JD.segment, threads: 1 };
    check!(*f == want, "the post {f:?}, not {want:?}");
    // A round on a steady disk: no post.
    let row = r.entries(GA, 1, 100);
    let (one, last) = (row[0].bytes(), row[0].chain);
    send(&j, row, true)?;
    let got = said(&j, last, 0);
    check!(posts(&got).is_empty(), "a steady disk posted: {got:?}");
    // Space freed while nothing is written: one post alone, holding the
    // row written since.
    d.room(ROOM + (1 << 20));
    let got = said(&j, 0, 1);
    let want = Free { free: ROOM + (1 << 20) + room - bytes - one, written: one, reserve: JD.segment, threads: 1 };
    check!(posts(&got) == [want], "after space was freed: {got:?}, not {want:?}");
    j.stop();
    Ok(())
}

/// The first byte after a segment's header and first chain number: 1 for
/// a segment opened from the reserve (SHAPES 6.6).
fn from_reserve(path: &std::path::Path) -> u8 {
    std::fs::read(path).map_or(0, |b| b[usize::try_from(HEADER).unwrap_or(36) + 8])
}

fn the_reserve_is_opened_when_no_spare_can_be_made() -> Result<(), String> {
    let mut m = Machine::new();
    let (d, _o, j, mut r) = first(&mut m)?;
    made(&m, &["spare-1-2", "reserve-1"])?;
    let size = std::fs::metadata(m.path("e1/reserve-1")).map_or(0, |f| f.len());
    check!(size == JD.segment, "the reserve is {size} bytes");
    // Room for no spare: the spare in hand is named, then the reserve.
    d.room(1000);
    let (mut sent, mut marks, mut stop) = (Vec::new(), Vec::new(), None);
    for _ in 0..300 {
        let rows = r.entries(GA, 1, 900);
        sent.extend(rows.clone());
        if send(&j, rows, true).is_err() {
            break;
        }
        let (got, s) = until(&j, sent.last().map_or(0, |r: &Row| r.chain));
        marks.extend(got);
        if s.is_some() {
            stop = s;
            break;
        }
    }
    check!(matches!(&stop, Some(::io::journal::Stop::Full(f)) if f.code == 71), "the stop: {stop:?}");
    drop(j);
    let mut segs: Vec<(u64, u8)> = std::fs::read_dir(m.path("e1"))
        .map_err(|e| e.to_string())?
        .flatten()
        .filter_map(|e| {
            let n = e.file_name().into_string().ok()?;
            let chain = n.strip_prefix("journal-1-")?.parse().ok()?;
            Some((chain, from_reserve(&e.path())))
        })
        .collect();
    segs.sort_unstable();
    let marked: Vec<u8> = segs.iter().map(|s| s.1).collect();
    check!(marked.len() == 3 && marked[..2] == [0, 0] && marked[2] == 1, "segments, by field 3: {segs:?}");
    check!(!m.path("e1/reserve-1").exists(), "the reserve is still there");
    let most = marks.iter().max().copied().unwrap_or(0);
    let (_d2, o2) = m.life()?;
    let b2 = booted(&o2)?;
    check!(b2.start.next > most, "a marked row was lost: boot read to {}", b2.start.next - 1);
    Ok(())
}
