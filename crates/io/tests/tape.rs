//! The tape writer's table (spec/SHELL.md 2.9, "As built at H7"): each
//! buffer written whole and in order behind each file's header, with the
//! dir's member id; files named by their first event's number and rolled
//! before a buffer at the roll size; the window over this life's files; no
//! flush; a failed write that ends the tape while buffers still come back;
//! a writer that stalls fills the outbox past its cap; a stop that writes
//! every buffer given; and the buffers back, kept to the dial.

mod common;

use std::fs;
use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use ::io::dir::Opened;
use ::io::disk::RealDisk;
use ::io::tape::{events_in, Dials, Made, TapeEnd, TapeWriter, Trace};
use common::fault::{FaultDisk, Op};
use common::jr::Machine;
use wire::tape::{put_event, Event};

/// `n` ticks, numbered from `from`: whole events of 10 to 20 bytes.
fn buffer(from: u64, n: u64) -> Vec<u8> {
    let mut b = Vec::new();
    for i in from..from + n {
        put_event(&mut b, &Event::Tick { steady_ns: i, wall_ms: i * 7 });
    }
    b
}

/// A life on a fresh machine, and its writer with `dials`.
fn writer(dials: Dials) -> (Machine, Arc<FaultDisk>, Opened, TapeWriter, TapeEnd) {
    let mut m = Machine::new();
    let (d, o) = m.life().unwrap();
    let w = TapeWriter::start(o.life.files(), dials).unwrap();
    let end = w.end(0, 1 << 20).unwrap();
    (m, d, o, w, end)
}

/// Hands `b` through the kernel thread's end at once.
fn give(end: &mut TapeEnd, b: Vec<u8>) {
    let mut b = b;
    end.give(&mut b).unwrap();
    assert!(b.is_empty());
}

/// Tries the outbox until the writer is done with every buffer handed.
fn written(end: &mut TapeEnd) {
    let t = Instant::now();
    while !(end.flush().unwrap() && end.written()) {
        assert!(t.elapsed() < Duration::from_secs(10), "the writer never wrote what it was given");
        thread::sleep(Duration::from_millis(1));
    }
}

/// This life's tape files, by their first event's number: each name's
/// number and its bytes.
fn tapes(folder: &Path, epoch: u64) -> Vec<(u64, Vec<u8>)> {
    let mut out: Vec<(u64, Vec<u8>)> = fs::read_dir(folder)
        .unwrap()
        .filter_map(|e| {
            let name = e.unwrap().file_name().into_string().unwrap();
            let n = name.strip_prefix(&format!("tape-{epoch}-0-"))?.parse().unwrap();
            Some((n, fs::read(folder.join(&name)).unwrap()))
        })
        .collect();
    out.sort_by_key(|(n, _)| *n);
    out
}

#[test]
fn buffers_go_whole_and_in_order_behind_the_header() {
    let (_m, d, o, w, mut end) = writer(Dials { hand: 1, ..Dials::SHELL });
    // The writer has made nothing yet: its calls start here.
    let from = d.log().len();
    let mut all = Vec::new();
    for k in 0..50 {
        let b = buffer(k * 10, 10);
        all.extend_from_slice(&b);
        // `after` hands a buffer once it holds the dial's bytes: one here.
        let mut b = b;
        end.after(&mut b).unwrap();
        assert!(b.is_empty(), "a buffer at the dial was not handed");
    }
    written(&mut end);
    let counts = Arc::clone(w.counts());
    w.stop();
    let files = tapes(o.life.folder(), o.life.epoch());
    assert_eq!(files.iter().map(|(n, _)| *n).collect::<Vec<_>>(), [0], "one file, named by event 0");
    let read = wire::tape::read(&files[0].1).unwrap();
    assert_eq!(read.header.epoch, o.life.epoch());
    assert_eq!(read.header.member, o.life.member(), "the header holds the dir's member id");
    assert_eq!((read.events, read.torn), (&all[..], 0));
    assert_eq!(counts.events.load(Ordering::Acquire), 500);
    assert_eq!(counts.done.load(Ordering::Acquire), 50);
    assert_eq!(counts.lost.load(Ordering::Acquire), 0);
    // A tape file is never flushed, nor its folder for it.
    let log = d.log().split_off(from);
    let calls: Vec<Op> = log
        .iter()
        .filter(|c| c.path.file_name().is_some_and(|n| n.to_string_lossy().starts_with("tape-")))
        .map(|c| c.op)
        .collect();
    assert!(calls.iter().all(|op| matches!(op, Op::CreateNew | Op::WriteAllAt)), "{calls:?}");
    assert!(log.iter().all(|c| !matches!(c.op, Op::SyncDir | Op::SyncData | Op::SyncAll)), "a flush: {log:?}");
}

#[test]
fn a_file_rolls_before_a_buffer_at_its_size() {
    let roll = 1_000;
    let (_m, _d, o, w, mut end) = writer(Dials { hand: 1, roll, window: 1 << 20, ..Dials::SHELL });
    let mut all = Vec::new();
    let mut sizes = Vec::new();
    let mut from = 0;
    for k in 0..40 {
        // Buffers of 5 to 29 events, so files end at uneven counts.
        let n = 5 + (k * 7) % 25;
        let b = buffer(from, n);
        from += n;
        sizes.push(b.len());
        all.extend_from_slice(&b);
        give(&mut end, b);
    }
    written(&mut end);
    w.stop();
    let files = tapes(o.life.folder(), o.life.epoch());
    assert!(files.len() > 3, "no roll came: {} files", files.len());
    let most = u64::try_from(*sizes.iter().max().unwrap()).unwrap();
    let mut joined = Vec::new();
    let mut events = 0;
    for (n, bytes) in &files {
        assert_eq!(*n, events, "a file is named by its first event's number");
        let read = wire::tape::read(bytes).unwrap();
        assert_eq!(read.torn, 0, "file {n} ends inside an event");
        assert_eq!(read.header.member, o.life.member());
        let len = u64::try_from(bytes.len()).unwrap();
        assert!(len < roll + most, "file {n} holds {len} bytes, past the roll by more than a buffer");
        events += events_in(read.events);
        joined.extend_from_slice(read.events);
    }
    for (_, bytes) in &files[..files.len() - 1] {
        assert!(u64::try_from(bytes.len()).unwrap() >= roll, "a file rolled before the roll size");
    }
    assert_eq!(joined, all, "the files joined are the tape");
}

#[test]
fn the_window_keeps_the_newest_files() {
    let (roll, window) = (1_000, 3_500);
    let (_m, _d, o, w, mut end) = writer(Dials { hand: 1, roll, window, ..Dials::SHELL });
    let mut all = Vec::new();
    for k in 0..60 {
        let b = buffer(k * 30, 30);
        all.extend_from_slice(&b);
        give(&mut end, b);
    }
    written(&mut end);
    let counts = Arc::clone(w.counts());
    w.stop();
    let files = tapes(o.life.folder(), o.life.epoch());
    let made = counts.files.load(Ordering::Acquire);
    let removed = counts.removed.load(Ordering::Acquire);
    assert!(removed > 0, "the window removed nothing");
    assert_eq!(u64::try_from(files.len()).unwrap(), made - removed);
    let held: usize = files.iter().map(|(_, b)| b.len()).sum();
    // At the last roll the files held the window or less, and the file
    // begun then has grown since by less than a roll and a buffer.
    assert!(u64::try_from(held).unwrap() < window + roll + 1_000, "{held} bytes kept");
    // What is kept is the tape's end, whole.
    let mut joined = Vec::new();
    let mut at = files[0].0;
    for (n, bytes) in &files {
        assert_eq!(*n, at);
        let read = wire::tape::read(bytes).unwrap();
        at += events_in(read.events);
        joined.extend_from_slice(read.events);
    }
    assert!(all.ends_with(&joined), "the files kept are not the tape's end");
    assert_eq!(at, 1_800);
}

#[test]
fn a_failed_write_ends_the_tape_and_the_buffers_still_come_back() {
    let (_m, d, o, w, mut end) = writer(Dials { hand: 1, keep: 2, ..Dials::SHELL });
    // Room for the header and a few buffers.
    d.room(3_000);
    let mut sent = 0;
    for k in 0..40 {
        let b = buffer(k * 40, 40);
        sent += b.len();
        give(&mut end, b);
    }
    written(&mut end);
    // The kernel thread's end takes the buffers back, emptied, at its next
    // give, and keeps two.
    let mut none = Vec::new();
    end.give(&mut none).unwrap();
    assert_eq!(end.spares(), 2);
    let counts = Arc::clone(w.counts());
    assert!(counts.failed.get().is_some(), "no failure was kept");
    let lost = counts.lost.load(Ordering::Acquire);
    assert!(lost > 0 && lost < u64::try_from(sent).unwrap(), "{lost} of {sent} let go");
    // No write after the one that failed.
    let writes = d.log().iter().filter(|c| c.op == Op::WriteAllAt).count();
    give(&mut end, buffer(0, 5));
    written(&mut end);
    assert_eq!(d.log().iter().filter(|c| c.op == Op::WriteAllAt).count(), writes, "a write after the tape ended");
    assert_eq!(counts.lost.load(Ordering::Acquire), lost + u64::try_from(buffer(0, 5).len()).unwrap());
    w.stop();
    // What went is one file of whole events, a torn last one cut.
    let files = tapes(o.life.folder(), o.life.epoch());
    assert_eq!(files.len(), 1);
    assert!(files[0].1.len() <= 3_000);
    let read = wire::tape::read(&files[0].1).unwrap();
    assert!(events_in(read.events) > 0);
    assert!(counts.written.load(Ordering::Acquire) < 3_000);
}

#[test]
fn a_stalled_writer_fills_the_outbox_past_its_cap() {
    let mut m = Machine::new();
    let (d, o) = m.life().unwrap();
    let w = TapeWriter::start(o.life.files(), Dials { hand: 1, queue: 2, ..Dials::SHELL }).unwrap();
    let mut end = w.end(0, 2_000).unwrap();
    let pause = d.pause(&[Op::WriteAllAt], "tape-*");
    give(&mut end, buffer(0, 50));
    assert!(pause.arrived(), "the writer never came to its write");
    let mut k = 1;
    while !end.over() {
        assert!(k < 100, "the outbox never passed its cap");
        give(&mut end, buffer(k * 50, 50));
        k += 1;
    }
    assert!(!end.under_half() && !end.written());
    pause.go();
    written(&mut end);
    assert!(end.under_half());
    w.stop();
    let files = tapes(o.life.folder(), o.life.epoch());
    let read = wire::tape::read(&files[0].1).unwrap();
    assert_eq!(read.events, &buffer(0, k * 50)[..], "the outbox kept the buffers in order");
}

#[test]
fn a_stop_writes_every_buffer_given() {
    let (_m, _d, o, w, mut end) = writer(Dials { hand: 1, queue: 512, ..Dials::SHELL });
    for k in 0..300 {
        give(&mut end, buffer(k * 20, 20));
    }
    assert!(end.flush().unwrap(), "the queue held them all");
    // The stop comes at once: the writer still writes all it was given.
    let counts = Arc::clone(w.counts());
    w.stop();
    assert_eq!(counts.done.load(Ordering::Acquire), 300);
    let files = tapes(o.life.folder(), o.life.epoch());
    let read = wire::tape::read(&files[0].1).unwrap();
    assert_eq!(read.events, &buffer(0, 6_000)[..]);
}

#[test]
fn a_buffer_under_the_dial_stays() {
    let (_m, _d, _o, w, mut end) = writer(Dials { hand: 4_096, ..Dials::SHELL });
    let mut b = buffer(0, 10);
    let len = b.len();
    end.after(&mut b).unwrap();
    assert_eq!(b.len(), len, "a buffer under the dial was handed");
    while b.len() < 4_096 {
        b.extend_from_slice(&buffer(0, 10));
    }
    end.after(&mut b).unwrap();
    assert!(b.is_empty() && b.capacity() >= 4_096, "a buffer at the dial stayed, or its swap was not made room for");
    written(&mut end);
    w.stop();
}

/// A life's `node-<E>` for the trace's reader, with nothing to say.
fn made() -> Made {
    Made {
        every: 1024,
        me: 0,
        hosts: vec!["127.0.0.1:1".into()],
        seed: [7; 16],
        key: [8; 16],
        raft: kernel::Dials::default(),
        flow: kernel::flow::Dials::default(),
        fresh_ms: 1000,
        session_ms: 1500,
        election_ms: 500,
        project: "shop".into(),
        thread: 0,
        group: "all".into(),
        threads: ::io::tape::Threads::One,
    }
}

/// A life that wrote many files, its record beside them, stopped: the dir
/// it is in, the life and the tape it wrote.
fn rolled(dials: Dials) -> (Machine, Opened, Vec<u8>) {
    let (m, _d, o, w, mut end) = writer(dials);
    made().write(&o.life.files()).unwrap();
    let mut all = Vec::new();
    for k in 0..60 {
        let b = buffer(k * 30, 30);
        all.extend_from_slice(&b);
        give(&mut end, b);
    }
    written(&mut end);
    w.stop();
    (m, o, all)
}

fn dir_of(o: &Opened) -> &Path {
    o.life.folder().parent().unwrap()
}

/// The trace's reader checks the files follow one another (the review's
/// plant P13): a hole between two tape files, where a file is gone, is
/// refused, by the event number the missing file should have begun at.
#[test]
fn a_hole_between_two_tape_files_is_refused() {
    let (_m, o, _all) = rolled(Dials { hand: 1, roll: 1_000, window: 1 << 20, ..Dials::SHELL });
    let files = tapes(o.life.folder(), o.life.epoch());
    assert!(files.len() > 3, "no roll came: {} files", files.len());
    let ok = Trace::read(&RealDisk, dir_of(&o)).unwrap();
    assert_eq!((ok.lives.len(), ok.lives[0].from), (1, 0), "a whole tape reads from event 0");
    let gone = files[1].0;
    fs::remove_file(o.life.folder().join(format!("tape-{}-0-{gone}", o.life.epoch()))).unwrap();
    let err = Trace::read(&RealDisk, dir_of(&o)).unwrap_err().to_string();
    assert!(err.contains("begins at event"), "{err}");
}

/// A life past the window (SHELL 2.9, "H7's review fixes", pick 5): the
/// window took its first files, so its tape begins past event 0. It reads,
/// from its first kept event, as the tape's end, whole, and says where it
/// begins; it is not refused.
#[test]
fn a_life_past_the_window_reads_from_its_first_kept_event() {
    let (_m, o, all) = rolled(Dials { hand: 1, roll: 1_000, window: 3_500, ..Dials::SHELL });
    let files = tapes(o.life.folder(), o.life.epoch());
    assert!(files[0].0 > 0, "the window took nothing");
    let t = Trace::read(&RealDisk, dir_of(&o)).unwrap();
    let life = &t.lives[0];
    assert_eq!(life.from, files[0].0, "where the kept tape begins");
    assert_eq!(life.files, files.iter().map(|(n, _)| *n).collect::<Vec<_>>());
    assert!(all.ends_with(&life.tape[wire::file::HEADER as usize..]), "the kept tape is the tape's end");
    assert_eq!(life.torn, 0);
}

/// The ticks of `buffer` with small numbers all have one size.
fn tick() -> usize {
    buffer(0, 1).len()
}

/// A quiet thread's buffer is handed by its age (spec/SHELL.md 2.15, "As
/// built at HT6: the picks", 14): at a look `age_ns` after the last hand and
/// not one nanosecond before, a hand by size counted from the look that
/// sees it, ticks alone never, and an empty buffer never.
#[test]
fn a_quiet_buffer_is_handed_at_its_age() {
    let (_m, _d, o, w, mut end) = writer(Dials { hand: 4_096, age_ns: 1_000, ..Dials::SHELL });
    let mut b = buffer(0, 3);
    end.aged(&mut b, 5_000).unwrap();
    assert_eq!(b.len(), 3 * tick(), "ticks alone were handed");
    end.more();
    end.aged(&mut b, 5_000).unwrap();
    assert!(b.is_empty(), "a buffer past its age stayed");
    b.extend_from_slice(&buffer(3, 1));
    end.more();
    end.aged(&mut b, 5_999).unwrap();
    assert_eq!(b.len(), tick(), "a buffer under its age was handed");
    end.aged(&mut b, 6_000).unwrap();
    assert!(b.is_empty(), "a buffer at its age stayed");
    // The hand took what was more than ticks with it.
    b.extend_from_slice(&buffer(4, 1));
    end.aged(&mut b, 9_000).unwrap();
    assert_eq!(b.len(), tick(), "ticks alone were handed after a hand by age");
    // A hand by size at some step before 9,500: its look starts the age.
    while b.len() < 4_096 {
        b.extend_from_slice(&buffer(5, 1));
    }
    end.more();
    end.after(&mut b).unwrap();
    assert!(b.is_empty());
    b.extend_from_slice(&buffer(6, 1));
    end.more();
    end.aged(&mut b, 9_500).unwrap();
    end.aged(&mut b, 10_499).unwrap();
    assert_eq!(b.len(), tick(), "a buffer was handed under its age after a hand by size");
    end.aged(&mut b, 10_500).unwrap();
    assert!(b.is_empty(), "a buffer at its age after a hand by size stayed");
    // With the tape off the buffer holds nothing.
    end.more();
    end.aged(&mut b, 20_000).unwrap();
    written(&mut end);
    w.stop();
    let bytes: usize = tapes(o.life.folder(), o.life.epoch()).iter().map(|(_, b)| b.len()).sum();
    assert_eq!(bytes % tick(), usize::try_from(wire::file::HEADER).unwrap() % tick(), "whole ticks behind one header");
}

/// A thread that hands by age for long makes no new buffer: each hand's
/// next one is a spare or one the writer gave back.
#[test]
fn hands_by_age_make_no_new_buffer() {
    let (_m, _d, _o, w, mut end) = writer(Dials { age_ns: 1_000, keep: 2, ..Dials::SHELL });
    let (mut b, mut seen) = (Vec::with_capacity(64), std::collections::BTreeSet::new());
    for k in 1..=60 {
        b.extend_from_slice(&buffer(k, 2));
        end.more();
        end.aged(&mut b, k * 1_000).unwrap();
        assert!(b.is_empty());
        seen.insert(b.as_ptr() as usize);
        written(&mut end);
    }
    // The one it began with, given back like the others, and the two spares.
    assert!(seen.len() <= 3, "{} buffers for 60 hands", seen.len());
    w.stop();
}

/// A file rolls when it holds the roll size exactly (the review's plant
/// P1, `>` for `>=`): a buffer that fills the file to the byte, then one
/// more, which must begin a second file; a buffer one byte short of the
/// roll size does not.
#[test]
fn a_file_at_exactly_the_roll_size_rolls() {
    let head = u64::from(wire::file::HEADER);
    let t = u64::try_from(tick()).unwrap();
    let roll = head + 4 * t;
    let (_m, _d, o, w, mut end) = writer(Dials { hand: 1, roll, window: 1 << 20, ..Dials::SHELL });
    give(&mut end, buffer(0, 3));
    give(&mut end, buffer(3, 1));
    written(&mut end);
    assert_eq!(tapes(o.life.folder(), o.life.epoch()).len(), 1, "a file one tick under the roll size rolled");
    give(&mut end, buffer(4, 1));
    written(&mut end);
    w.stop();
    let files = tapes(o.life.folder(), o.life.epoch());
    assert_eq!(
        files.iter().map(|(n, b)| (*n, u64::try_from(b.len()).unwrap())).collect::<Vec<_>>(),
        [(0, roll), (4, head + t)]
    );
}

/// A buffer is handed when it holds the dial's bytes exactly (the review's
/// plant P22), and one byte under stays.
#[test]
fn a_buffer_is_handed_at_the_dial_exactly() {
    let hand = 10 * tick();
    let (_m, _d, _o, w, mut end) = writer(Dials { hand, ..Dials::SHELL });
    let mut b = buffer(0, 9);
    end.after(&mut b).unwrap();
    assert_eq!(b.len(), 9 * tick(), "a buffer under the dial was handed");
    b.extend_from_slice(&buffer(9, 1));
    assert_eq!(b.len(), hand);
    end.after(&mut b).unwrap();
    assert!(b.is_empty(), "a buffer at the dial was not handed");
    written(&mut end);
    w.stop();
}

/// The window's removal skips a file that is gone (SHELL 2.9, "H7's review
/// fixes", pick 7): the oldest file is removed behind the writer's back,
/// and the next roll's removal of it finds nothing. The tape goes on, no
/// failure is kept, and the window still holds. The old code ended the
/// tape.
#[test]
fn a_file_the_window_finds_gone_does_not_end_the_tape() {
    let (_m, _d, o, w, mut end) = writer(Dials { hand: 1, roll: 1_000, window: 3_500, ..Dials::SHELL });
    let mut from = 0;
    while tapes(o.life.folder(), o.life.epoch()).len() < 3 {
        give(&mut end, buffer(from, 30));
        from += 30;
        written(&mut end);
    }
    let epoch = o.life.epoch();
    let oldest = tapes(o.life.folder(), epoch)[0].0;
    fs::remove_file(o.life.folder().join(format!("tape-{epoch}-0-{oldest}"))).unwrap();
    for _ in 0..60 {
        give(&mut end, buffer(from, 30));
        from += 30;
        written(&mut end);
    }
    let counts = Arc::clone(w.counts());
    w.stop();
    assert!(counts.failed.get().is_none(), "the tape ended: {:?}", counts.failed.get());
    assert_eq!(counts.lost.load(Ordering::Acquire), 0);
    let held: usize = tapes(o.life.folder(), epoch).iter().map(|(_, b)| b.len()).sum();
    assert!(u64::try_from(held).unwrap() < 3_500 + 1_000 + 1_000, "{held} bytes kept: the window did not hold");
}

/// The kernel thread's end makes its spares when it is made, so the first
/// swaps allocate nothing on the kernel thread (SHELL 2.9, "H7's review
/// fixes", pick 7); a give takes one, and the writer hands the buffer back.
#[test]
fn a_new_end_holds_its_spares() {
    let (_m, d, _o, w, mut end) = writer(Dials { hand: 1, keep: 3, ..Dials::SHELL });
    assert_eq!(end.spares(), 3);
    let pause = d.pause(&[Op::WriteAllAt], "tape-*");
    let mut b = buffer(0, 5);
    end.give(&mut b).unwrap();
    assert!(pause.arrived());
    assert_eq!((end.spares(), b.capacity() >= 2), (2, true), "a give took no spare");
    pause.go();
    written(&mut end);
    w.stop();
}
