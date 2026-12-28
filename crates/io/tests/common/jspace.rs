//! The journal's half of a full disk (spec/HEAL.md 2.11, "Node's and
//! `io`'s half, as built"): the free space it posts each thread, and the
//! reserve its segment maker keeps.
//!
//! - A round that flushes posts the free space after its marks: the
//!   room planted, the unwritten room of the segment, the spare's room;
//!   the rows written since; the reserve's size; one thread.
//! - A round on a steady disk posts nothing; space freed while nothing is
//!   written is posted alone within the idle read's time.
//! - On a disk of two threads, one that writes alone is posted again as
//!   its share drifts, so it never goes short with room.
//! - A thread's snapshot room, given with its buffers, is posted to every
//!   thread as the disk's, its threads' largest, again at each change; a
//!   join posts every thread the new count of threads.
//! - Once the reserve is opened a post counts none of its room.
//! - The maker keeps a reserve at the segment's size (`journal.13`), and
//!   opens it, marked (`.14`), only when no spare can be made; with
//!   neither the journal stops `disk-full`, every marked row kept.

use std::thread;
use std::time::{Duration, Instant};

use ::io::journal::{Buffer, Dials, Free, Journal, Said};
use ::io::port::Bell;
use ::io::segment::HEAD;
use kernel::full::{Level, Space};
use kernel::Row;
use wire::file::HEADER;

use super::jr::*;
use super::jrows::first;
use crate::check;

/// The table.
pub const SPACE_ROWS: &[(&str, super::Row)] = &[
    ("a_flushing_round_posts_free_space_after_its_marks", a_flushing_round_posts_free_space_after_its_marks),
    ("the_reserve_is_opened_when_no_spare_can_be_made", the_reserve_is_opened_when_no_spare_can_be_made),
    ("the_reserve_is_opened_after_every_written_spare", the_reserve_is_opened_after_every_written_spare),
    ("a_thread_that_writes_alone_is_posted_again", a_thread_that_writes_alone_is_posted_again),
    ("a_thread_s_snapshot_room_is_posted_to_every_thread", a_thread_s_snapshot_room_is_posted_to_every_thread),
    ("a_join_posts_every_thread_the_new_count", a_join_posts_every_thread_the_new_count),
    ("a_post_counts_no_room_of_the_reserve", a_post_counts_no_room_of_the_reserve),
];

/// The room a row plants, past every line of the tables' dials.
pub const ROOM: u64 = 50 << 20;

/// Waits for each of `names` in this life's folder.
pub fn made(m: &Machine, names: &[&str]) -> Result<(), String> {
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

fn a_flushing_round_posts_free_space_after_its_marks() -> Result<(), String> {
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
    check!(matches!(got.last(), Some(Said::Mark(m)) if m.chain >= last), "no mark: {got:?}");
    // The segment's room and the spare's, each its size less its head.
    let room = 2 * (JD.segment - HEAD);
    let want = Free { free: ROOM + room - bytes, written: bytes, reserve: JD.segment, threads: 1, room: 0 };
    check!(!posts(&got).contains(&want), "the round's post ahead of its mark: {got:?}");
    let next = said(&j, 0, 1);
    check!(posts(&next) == [want], "no post right after the round's mark: {next:?}, not {want:?}");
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
    let want =
        Free { free: ROOM + (1 << 20) + room - bytes - one, written: one, reserve: JD.segment, threads: 1, room: 0 };
    check!(posts(&got) == [want], "after space was freed: {got:?}, not {want:?}");
    j.stop();
    Ok(())
}

/// Thread 1 of two writes 1.75 MiB alone, 64 KiB a buffer, in one segment
/// of 4 MiB, on a disk 4.9 MiB past the threshold: its share 2.45 MiB past
/// it. Each buffer waits for the mark of the one before, so a slow disk
/// does not leave the posts behind the sends: the test disk reads the
/// whole segment at each flush. Each buffer is spent at once from a `Space` fed thread 1's posts, as
/// Node holds it. Its share of the disk stays above 1.5 MiB past the
/// threshold, over the short line at 1 MiB: posted again each time it
/// drifts 64 KiB, it never goes short. With no post past the first, its own
/// rows would count in full and it would go short after about 1.5 MiB.
fn a_thread_that_writes_alone_is_posted_again() -> Result<(), String> {
    let mut m = Machine::new();
    let (d, o) = m.life()?;
    let b = booted(&o)?;
    let look = o.life.look().map_err(|e| format!("the look: {e}"))?;
    let dials = Dials { segment: 4 << 20, ..JD };
    let mut j =
        Journal::start(o.life.files(), look, b.start.clone(), dials).map_err(|e| format!("the journal: {e}"))?;
    made(&m, &["spare-1-2", "reserve-1"])?;
    d.room(1 << 20);
    let _front = j.port(1 << 20).ok_or("no port")?;
    let (mut port, said) = j.join(1, 1 << 20, Bell::new()).ok_or("no join of thread 1")?;
    let _two = j.join(2, 1 << 20, Bell::new()).ok_or("no join of thread 2")?;
    let mut space = Space::new();
    space.room(64 << 10);
    // The posts within `wait`, and past it until a mark covers `chain`.
    let take = |space: &mut Space, wait: Duration, chain: u64| -> Result<usize, String> {
        let (end, mut n, mut marked) = (Instant::now() + wait, 0, chain == 0);
        let most = Instant::now() + Duration::from_secs(5);
        while Instant::now() < end || !marked {
            check!(Instant::now() < most, "no mark of chain {chain} in 5 s");
            match said.try_recv().map_err(|_| "thread 1's queue is gone")? {
                Some(Said::Free(f)) => {
                    space.told(f.free, f.written, f.reserve, f.threads, f.room);
                    n += 1;
                }
                Some(Said::Stop(s)) => return Err(format!("the journal stopped: {s:?}")),
                Some(Said::Mark(m)) => marked |= m.chain >= chain,
                None => thread::sleep(Duration::from_millis(1)),
            }
        }
        Ok(n)
    };
    // The first post, at the idle read: thread 1 has had none.
    check!(take(&mut space, Duration::from_millis(300), 0)? >= 1, "thread 1 had no first post");
    check!(space.level() == Level::Room, "thread 1 starts {:?}", space.level());
    let mut rows = Rows::from(1);
    let (mut wrote, mut posts) = (0u64, 0);
    while wrote < (7 << 20) / 4 {
        let b = rows.entries(GA, 16, 4000);
        let bytes: u64 = b.iter().map(Row::bytes).sum();
        let chain = b[b.len() - 1].chain;
        port.try_send(Buffer { thread: 1, rows: b, flush: true, room: 0 }).map_err(|_| "the journal is gone")?;
        check!(port.flush().map_err(|_| "the journal is gone")?, "the queue is full");
        space.spent(bytes);
        wrote += bytes;
        posts += take(&mut space, Duration::from_millis(20), chain)?;
        check!(
            space.level() == Level::Room,
            "thread 1 went {:?} with room, at {wrote} bytes written alone and {posts} posts since its first",
            space.level()
        );
    }
    posts += take(&mut space, Duration::from_millis(300), 0)?;
    check!(space.level() == Level::Room, "thread 1 is {:?} after {posts} posts", space.level());
    // Its share falls by half its rows: a post about each 128 KiB.
    check!(posts >= 10, "thread 1 was posted again {posts} times for {wrote} bytes");
    j.stop();
    Ok(())
}

/// The posts `said` gives within `wait`.
fn frees(said: &::io::port::PortIn<Said>, wait: Duration) -> Result<Vec<Free>, String> {
    let (end, mut out) = (Instant::now() + wait, Vec::new());
    while Instant::now() < end {
        match said.try_recv().map_err(|_| "the queue is gone")? {
            Some(Said::Free(f)) => out.push(f),
            Some(Said::Stop(s)) => return Err(format!("the journal stopped: {s:?}")),
            Some(Said::Mark(_)) => {}
            None => thread::sleep(Duration::from_millis(1)),
        }
    }
    Ok(out)
}

/// The disk's snapshot room in each post `said` gives within `wait`.
fn rooms(said: &::io::port::PortIn<Said>, wait: Duration) -> Result<Vec<u64>, String> {
    Ok(frees(said, wait)?.iter().map(|f| f.room).collect())
}

/// Threads 1 and 2 joined, nothing written: thread 1 gives a snapshot
/// room of 3 MiB in a buffer with no rows, and each thread's next post
/// names it as the disk's, thread 2's too, though thread 2's own is 0.
/// Thread 1's room back to 0 is posted again at once. Red where the post
/// carries no room: thread 2 would keep its own room alone and could take
/// the room thread 1's cut needs (`journal.15`).
fn a_thread_s_snapshot_room_is_posted_to_every_thread() -> Result<(), String> {
    let mut m = Machine::new();
    let (d, o) = m.life()?;
    let b = booted(&o)?;
    let look = o.life.look().map_err(|e| format!("the look: {e}"))?;
    let mut j = Journal::start(o.life.files(), look, b.start.clone(), JD).map_err(|e| format!("the journal: {e}"))?;
    // The spare and the reserve made: from here no file grows.
    made(&m, &["spare-1-2", "reserve-1"])?;
    d.room(ROOM);
    let _front = j.port(1 << 20).ok_or("no port")?;
    let (mut one, said1) = j.join(1, 1 << 20, Bell::new()).ok_or("no join of thread 1")?;
    let (_two, said2) = j.join(2, 1 << 20, Bell::new()).ok_or("no join of thread 2")?;
    let first = (rooms(&said1, Duration::from_millis(300))?, rooms(&said2, Duration::from_millis(1))?);
    check!(first == (vec![0], vec![0]), "the first posts name {first:?}");
    for room in [3 << 20, 0] {
        one.try_send(Buffer { thread: 1, rows: Vec::new(), flush: false, room }).map_err(|_| "the journal is gone")?;
        check!(one.flush().map_err(|_| "the journal is gone")?, "the queue is full");
        let got = (rooms(&said1, Duration::from_millis(300))?, rooms(&said2, Duration::from_millis(1))?);
        check!(got == (vec![room], vec![room]), "thread 1's room {room} gave the posts {got:?}");
    }
    j.stop();
    Ok(())
}

/// Thread 1 joined and posted, one thread; thread 2 joins, nothing
/// written: at the next read thread 1 is posted again, naming two, and
/// thread 2 has its first post. Red where a change in the count of threads
/// is not posted: thread 1 would keep a share of the space above the
/// threshold for one thread, twice its own.
fn a_join_posts_every_thread_the_new_count() -> Result<(), String> {
    let mut m = Machine::new();
    let (d, o) = m.life()?;
    let b = booted(&o)?;
    let look = o.life.look().map_err(|e| format!("the look: {e}"))?;
    let mut j = Journal::start(o.life.files(), look, b.start.clone(), JD).map_err(|e| format!("the journal: {e}"))?;
    // The spare and the reserve made: from here no file grows.
    made(&m, &["spare-1-2", "reserve-1"])?;
    d.room(ROOM);
    let _front = j.port(1 << 20).ok_or("no port")?;
    let (_one, said1) = j.join(1, 1 << 20, Bell::new()).ok_or("no join of thread 1")?;
    let count = |f: Vec<Free>| f.iter().map(|f| f.threads).collect::<Vec<_>>();
    let first = count(frees(&said1, Duration::from_millis(300))?);
    check!(first == [1], "thread 1's first posts name {first:?} threads");
    let (_two, said2) = j.join(2, 1 << 20, Bell::new()).ok_or("no join of thread 2")?;
    let got = (count(frees(&said1, Duration::from_millis(300))?), count(frees(&said2, Duration::from_millis(1))?));
    check!(got == (vec![2], vec![2]), "after thread 2 joined the posts name {got:?} threads");
    j.stop();
    Ok(())
}

/// Room for no spare, 1,000 bytes, and rows written until the reserve is
/// opened: the next post, made due by a buffer that names a snapshot room,
/// holds the disk's free space alone, what is left of the 1,000, with no
/// room of the reserve (HEAL 2.11, "Free space"). Red where the reserve's
/// unwritten room counts as free: the post holds most of a segment more.
fn a_post_counts_no_room_of_the_reserve() -> Result<(), String> {
    let mut m = Machine::new();
    let (d, _o, j, mut r) = first(&mut m)?;
    made(&m, &["spare-1-2", "reserve-1"])?;
    d.room(1000);
    for _ in 0..300 {
        let rows = r.entries(GA, 1, 900);
        let last = rows[0].chain;
        send(&j, rows, true)?;
        let got = said(&j, last, 0);
        check!(!got.iter().any(|s| matches!(s, Said::Stop(_))), "the journal stopped first: {got:?}");
        if m.path("e1/reserve-1").exists() {
            continue;
        }
        let rows = r.entries(GA, 1, 100);
        let last = rows[0].chain;
        j.send(Buffer { thread: 0, rows, flush: true, room: 64 << 10 }).map_err(|_| "the journal is gone")?;
        said(&j, last, 0);
        let free: Vec<u64> = posts(&said(&j, 0, 1)).iter().map(|f| f.free).collect();
        check!(matches!(free[..], [f] if f <= 1000), "the post once the reserve was opened: {free:?}");
        j.stop();
        return Ok(());
    }
    Err("the reserve was never opened".into())
}

/// The first byte after a segment's header and first chain number: 1 for
/// a segment opened from the reserve (SHAPES 6.6).
fn from_reserve(path: &std::path::Path) -> u8 {
    std::fs::read(path).map_or(0, |b| b[usize::try_from(HEADER).unwrap_or(36) + 8])
}

fn the_reserve_is_opened_when_no_spare_can_be_made() -> Result<(), String> {
    opened_after(JD, &["spare-1-2", "reserve-1"])
}

/// With two spares kept written, both are named before the reserve is.
fn the_reserve_is_opened_after_every_written_spare() -> Result<(), String> {
    opened_after(Dials { written: 2, ..JD }, &["spare-1-2", "spare-1-3", "reserve-1"])
}

/// Waits for the `held` files, plants a disk with no room for a spare, and
/// writes until the journal stops: each spare was named, then the reserve,
/// marked, and boot reads every marked row.
fn opened_after(dials: Dials, held: &[&str]) -> Result<(), String> {
    let mut m = Machine::new();
    let (d, o) = m.life()?;
    let j = journal_with(&o, booted(&o)?.start, dials)?;
    let mut r = Rows::from(1);
    made(&m, held)?;
    // A name is there before its blocks are.
    let whole = |n: &&str| size(&m.path(&format!("e1/{n}"))) == JD.segment;
    while !held.iter().all(whole) {
        thread::sleep(Duration::from_millis(1));
    }
    // Room for no spare: the ones in hand are named, then the reserve.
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
    let mut want = vec![0; held.len()];
    want.push(1);
    check!(marked == want, "segments, by field 3: {segs:?}");
    check!(!m.path("e1/reserve-1").exists(), "the reserve is still there");
    let most = marks.iter().max().copied().unwrap_or(0);
    let (_d2, o2) = m.life()?;
    let b2 = booted(&o2)?;
    check!(b2.start.next > most, "a marked row was lost: boot read to {}", b2.start.next - 1);
    Ok(())
}
