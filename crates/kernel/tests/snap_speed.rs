//! A group snapshot's timed reading (spec/HEAL.md 2.10, "As built in the
//! kernel"; step G2: the cut and the load are bulk paths, and a piece
//! bounds the kernel's step while either runs, HEAL 7.1 item 2). A
//! reading, never a bar: every number it prints is provisional until the
//! quiet machine reads it.
//!
//! Its frame. A group of 10,000 or 1,000,000 rows, each key two text steps
//! (one of 64 partitions, then `row-` and eight digits: 20 bytes) and each
//! value a text of 24 bytes, put into their places in a seeded shuffle, so
//! the places' order is not the keys' (as first writes leave it). The
//! cases, each run 5 times and the median printed:
//! - `cut`: a cut opened and read whole, a piece of [`PIECE`] a step, the
//!   piece emptied each step as Node would after handing it out: rows a
//!   second, and each step's time, the first pass's and the second's
//!   apart (the median, the 99th percentile and the most);
//! - `load`: the cut's snapshot file loaded into a new group, a piece a
//!   step: rows a second, and each step's time.
//!
//! The yardsticks, timed the same way beside them: `wire`'s writer of the
//! same rows into one file (`put_snapshot`), and `wire`'s reader of that
//! file with a walk of its rows (`read`, `Read::rows`). The box is shared
//! and its speed swings; a swing moves all, so compare the ratios.
//!
//! The heap. The workspace forbids the `unsafe` a counting allocator
//! needs (the kernel's DESIGN 7.3 item 12), so room stands in, as
//! `tests/alloc.rs` explains: each step that grows the cut's room or the
//! piece's is counted as a heap call, the first pass's and the second's
//! apart. A load's room is the group's (`Group::room`, with the `tally`
//! feature) and its chunks'.
//!
//! Then the piece's size: the cut of 1,000,000 rows read with pieces of
//! 128 to 1,024 rows (8 to 64 KiB) and walks of 512 to 2,048 places, rows
//! a second and each step's median, 99th percentile and most, from which
//! [`PIECE`]'s first value is picked.
//!
//! Ignored in the suite: run it alone with
//! `cargo test --release -p kernel --features tally --test snap_speed -- --ignored --nocapture`.

#![allow(clippy::print_stdout)]

extern crate alloc;

mod common;

use core::hint::black_box;
use std::time::Instant;

use kernel::index::Key;
use kernel::snap::{Cut, Load, Piece, Size, PIECE};
use kernel::{Chunks, Group, GroupOpts};
use wire::change::{put_steps, Step};
use wire::file::Header;
use wire::snapshot::{put_snapshot, read, Row, Snapshot};
use wire::tape;
use wire::value::{put_value, Value};
use wire::Version;

const OPTS: GroupOpts = GroupOpts { resource: [5; 16], group: 1, slots: 4096, held: (0, 4096), key: Key::FIXED };

/// One row, owned.
type Owned = (Vec<u8>, Version, Vec<u8>);

/// `n` rows in a seeded shuffle: their keys, versions 1 to `n` and values.
fn rows(n: u32) -> Vec<Owned> {
    let mut out: Vec<Owned> = (0..n)
        .map(|i| {
            let mut key = Vec::new();
            put_steps(&mut key, &[Step::Text(&format!("p{:02}", i % 64)), Step::Text(&format!("row-{i:08}"))]);
            let mut value = Vec::new();
            put_value(&mut value, &Value::Text(format!("value-{i:018}")));
            (key, Version::new(0, u64::from(i) + 1).unwrap(), value)
        })
        .collect();
    let mut x = 0x9e37_79b9_7f4a_7c15u64;
    for i in (1..out.len()).rev() {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        out.swap(i, usize::try_from(x % (i as u64 + 1)).unwrap());
    }
    out
}

/// A snapshot file of `rows`, in the order given, with a cursor whose
/// sequences sum to `n`.
fn file(rows: &[Owned], n: u64) -> Vec<u8> {
    let cursor: Vec<(u16, Version)> =
        (0..4096u16).map(|s| (s, Version::new(0, if s == 0 { n } else { 0 }).unwrap())).collect();
    let s = Snapshot {
        header: Header { epoch: 1, member: [9; 16] },
        group: tape::Group { resource: OPTS.resource, group: OPTS.group },
        index: n,
        term: 1,
        voters: &[1],
        learners: &[],
        cursor: &cursor,
        streams: &[],
        writer_time: 0,
        sessions: &[],
        lapsed: &[],
        leases: &[],
    };
    let mut out = Vec::new();
    put_snapshot(&mut out, &s, rows.iter().map(|(key, version, bytes)| Row { key, version: *version, bytes }));
    out
}

/// A group holding `rows`, put into their places in the order given: the
/// tables from an empty file, then the rows straight into the load.
fn group(rows: &[Owned]) -> (Group, Chunks) {
    let head = file(&[], u64::try_from(rows.len()).unwrap());
    let s = read(&head).unwrap();
    let mut g = common::group(&OPTS);
    let mut c = Chunks::new();
    let mut load = Load::begin(&mut g, &s);
    let mut it = rows.iter().map(|(key, version, bytes)| Row { key, version: *version, bytes });
    while !load.piece(&mut g, &mut c, &mut it, PIECE) {}
    (g, c)
}

/// Each step's time, in nanoseconds.
#[derive(Default)]
struct Steps {
    walk: Vec<u64>,
    merge: Vec<u64>,
}

/// The median, the 99th percentile and the most of `ns`, in microseconds
/// with one place.
fn spread(ns: &mut [u64]) -> String {
    if ns.is_empty() {
        return "-".into();
    }
    ns.sort_unstable();
    // The entry at `per` thousandths of the way.
    let at = |per: usize| ns[(ns.len() - 1) * per / 1_000];
    let us = |n: u64| format!("{}.{}", n / 1_000, n % 1_000 / 100);
    format!("{} / {} / {} us", us(at(500)), us(at(990)), us(ns[ns.len() - 1]))
}

/// A cut of `g` read whole in pieces of `size`, the piece emptied each
/// step: the rows and bytes handed out, each step's time, and how many
/// steps grew the room, the first pass's and the second's.
fn cut(g: &Group, c: &Chunks, size: Size, piece: &mut Piece, steps: &mut Steps) -> (u64, u64, u32, u32) {
    let mut cut = Cut::open(g);
    let (mut rows, mut bytes, mut grew_walk, mut grew_merge) = (0u64, 0u64, 0u32, 0u32);
    let mut room = cut.room() + piece.room();
    loop {
        piece.clear();
        let walking = !cut.handing_out();
        let start = Instant::now();
        let done = cut.piece(g, c, size, piece);
        let ns = u64::try_from(start.elapsed().as_nanos()).unwrap();
        if walking {
            steps.walk.push(ns);
        } else {
            steps.merge.push(ns);
        }
        rows += u64::from(piece.len());
        bytes += piece.bytes();
        // The cut's room falls as its runs end: only a rise counts.
        let now = cut.room() + piece.room();
        if now > room {
            if walking {
                grew_walk += 1;
            } else {
                grew_merge += 1;
            }
        }
        room = now;
        black_box(&piece);
        if done {
            break;
        }
    }
    (rows, bytes, grew_walk, grew_merge)
}

/// The whole snapshot file of `g`, cut in pieces of [`PIECE`].
fn snapshot(g: &Group, c: &Chunks) -> Vec<u8> {
    let mut cut = Cut::open(g);
    let mut all = Piece::new();
    while !cut.piece(g, c, PIECE, &mut all) {}
    let owned: Vec<Owned> = all.rows().map(|r| (r.key.to_vec(), r.version, r.bytes.to_vec())).collect();
    file(&owned, g.applied())
}

/// `a / b` with two places.
fn ratio(a: u128, b: u128) -> String {
    let hundredths = a * 100 / b.max(1);
    format!("{}.{:02}", hundredths / 100, hundredths % 100)
}

/// Rows a second.
fn rate(rows: u64, ns: u128) -> String {
    let hundredths = u128::from(rows) * 100_000 / ns.max(1);
    format!("{}.{:02} M rows/s", hundredths / 100, hundredths % 100)
}

#[cfg(feature = "tally")]
fn group_room(g: &Group, c: &Chunks) -> u64 {
    let r = g.room();
    r.open
        + r.index
        + r.big
        + r.overlay
        + r.streams
        + r.tail
        + r.apply
        + r.warm
        + r.share
        + r.window
        + r.calls
        + r.ends
        + u64::from(c.count())
}

#[cfg(not(feature = "tally"))]
fn group_room(_: &Group, c: &Chunks) -> u64 {
    u64::from(c.count())
}

/// The median of five.
fn median(mut v: Vec<u128>) -> u128 {
    v.sort_unstable();
    v[v.len() / 2]
}

fn reading(n: u32) {
    let all = rows(n);
    let (g, c) = group(&all);
    let file = snapshot(&g, &c);
    let n64 = u64::from(n);
    println!("{n} rows, {} bytes of file", file.len());

    // The cut.
    let mut piece = Piece::new();
    let mut times = Vec::new();
    let mut steps = Steps::default();
    let mut grew = (0, 0);
    for run in 0..5 {
        let mut s = Steps::default();
        let start = Instant::now();
        let (rows, _, gw, gm) = cut(&g, &c, PIECE, &mut piece, &mut s);
        times.push(start.elapsed().as_nanos());
        assert_eq!(rows, n64);
        if run == 4 {
            steps = s;
            grew = (gw, gm);
        }
    }
    let cut_ns = median(times);
    println!(
        "  cut:  {}, {} steps; first pass {}, second {}; room grew in {} of its {} first-pass steps and {} of {} second",
        rate(n64, cut_ns),
        steps.walk.len() + steps.merge.len(),
        spread(&mut steps.walk.clone()),
        spread(&mut steps.merge.clone()),
        grew.0,
        steps.walk.len(),
        grew.1,
        steps.merge.len(),
    );

    // The load.
    let s = read(&file).unwrap();
    let mut times = Vec::new();
    let mut load_steps = Vec::new();
    let mut grown = 0u32;
    for run in 0..5 {
        let mut x = common::group(&OPTS);
        let mut cx = Chunks::new();
        let mut each = Vec::new();
        let mut rows = s.rows();
        let start = Instant::now();
        let mut load = Load::begin(&mut x, &s);
        let mut room = group_room(&x, &cx);
        let mut grew = 0u32;
        loop {
            let t = Instant::now();
            let done = load.piece(&mut x, &mut cx, &mut rows, PIECE);
            each.push(u64::try_from(t.elapsed().as_nanos()).unwrap());
            let now = group_room(&x, &cx);
            if now != room {
                grew += 1;
                room = now;
            }
            if done {
                break;
            }
        }
        times.push(start.elapsed().as_nanos());
        assert_eq!(load.rows(), n64);
        if run == 4 {
            load_steps = each;
            grown = grew;
        }
        black_box(&x);
    }
    let load_ns = median(times);
    println!(
        "  load: {}, {} steps of {}; room grew in {grown} steps",
        rate(n64, load_ns),
        load_steps.len(),
        spread(&mut load_steps)
    );

    // The yardsticks.
    let owned: Vec<Owned> = {
        let s = read(&file).unwrap();
        s.rows().map(|r| (r.key.to_vec(), r.version, r.bytes.to_vec())).collect()
    };
    let mut out = Vec::with_capacity(file.len());
    let mut times = Vec::new();
    for _ in 0..5 {
        out.clear();
        let cursor = [(0u16, Version::new(0, n64).unwrap())];
        let snap = Snapshot {
            header: Header { epoch: 1, member: [9; 16] },
            group: tape::Group { resource: OPTS.resource, group: OPTS.group },
            index: n64,
            term: 1,
            voters: &[1],
            learners: &[],
            cursor: &cursor,
            streams: &[],
            writer_time: 0,
            sessions: &[],
            lapsed: &[],
            leases: &[],
        };
        let start = Instant::now();
        put_snapshot(&mut out, &snap, owned.iter().map(|(key, version, bytes)| Row { key, version: *version, bytes }));
        times.push(start.elapsed().as_nanos());
        black_box(&out);
    }
    let write_ns = median(times);
    let mut times = Vec::new();
    for _ in 0..5 {
        let start = Instant::now();
        let s = read(black_box(&file)).unwrap();
        let walked = s.rows().fold(0u64, |a, r| a + (r.version.seq() & 1));
        times.push(start.elapsed().as_nanos());
        black_box(walked);
    }
    let read_ns = median(times);
    println!(
        "  yardsticks: wire's writer {}, wire's reader and walk {}; cut / writer {}, load / reader {} (time over time)",
        rate(n64, write_ns),
        rate(n64, read_ns),
        ratio(cut_ns, write_ns),
        ratio(load_ns, read_ns)
    );
}

#[test]
#[ignore = "a timed reading: run it alone"]
fn snapshot_cut_and_load_speed() {
    reading(10_000);
    reading(1_000_000);
    sizes();
}

/// The piece's size, on the cut of 1,000,000 rows.
fn sizes() {
    let all = rows(1_000_000);
    let (g, c) = group(&all);
    for size in [
        Size { rows: 128, bytes: 8 << 10, places: 512, keys: u32::MAX },
        PIECE,
        Size { rows: 512, bytes: 32 << 10, places: 1024, keys: u32::MAX },
        Size { rows: 1024, bytes: 64 << 10, places: 1024, keys: u32::MAX },
        Size { rows: 256, bytes: 16 << 10, places: 2048, keys: u32::MAX },
        Size { rows: 512, bytes: 32 << 10, places: 2048, keys: u32::MAX },
    ] {
        let mut piece = Piece::new();
        let mut times = Vec::new();
        let mut steps = Steps::default();
        for run in 0..5 {
            let mut s = Steps::default();
            let start = Instant::now();
            cut(&g, &c, size, &mut piece, &mut s);
            times.push(start.elapsed().as_nanos());
            if run == 4 {
                steps = s;
            }
        }
        println!(
            "pieces of {} rows or {} KiB, walks of {} places: cut {}, first pass {}, second {}",
            size.rows,
            size.bytes >> 10,
            size.places,
            rate(1_000_000, median(times)),
            spread(&mut steps.walk),
            spread(&mut steps.merge)
        );
    }
}
