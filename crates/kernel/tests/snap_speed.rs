//! A group snapshot's timed reading (spec/HEAL.md 2.10, "As built in the
//! kernel"; step G2: the cut and the load are bulk paths, and a piece
//! bounds the kernel's step while either runs, HEAL 7.1 item 2). A
//! reading, never a bar: every number it prints is provisional until the
//! quiet machine reads it.
//!
//! Its frame. A group of 10,000 or 1,000,000 rows, each key two text steps
//! (one of 64 partitions, then 12 bytes: 20 bytes in all) and each value a
//! text of 24 bytes, put into their places in a seeded shuffle, so the
//! places' order is not the keys' (as first writes leave it). Each is read
//! with two forms of key, since the cut's order compares a 16-byte prefix
//! first (the slot and a key's first 14 bytes): `late`, `row-` then eight
//! digits, so the keys of a partition share their first 14 bytes and
//! every compare reads on into the keys; and `early`, the eight digits
//! then `-row`, so most keys differ inside the prefix.
//!
//! Each round runs, in turn: a cut opened and read whole, a piece of
//! [`PIECE`] a step, the piece emptied each step as Node would after
//! handing it out; `wire`'s writer of the same rows into one file
//! (`put_snapshot`); the cut's file loaded into a new group, a piece a
//! step; and `wire`'s reader of the file with a walk of its rows (`read`,
//! `Read::rows`). The writer and the reader are the yardsticks: run beside
//! each round, so a swing of the shared box moves both sides of a ratio,
//! and each ratio (the cut's time over the writer's, the load's over the
//! reader's) is taken in its round and the median of the rounds' ratios
//! printed, with the median rates. Each step's time is kept from every
//! round, the cut's first pass and second apart: the median, the 99th
//! percentile and the most.
//!
//! The room. Each step's room is read after it (`Cut::room` and the
//! piece's): the most it reached, whole and a row, beside the keys'
//! bytes, as HEAL 2.10 states it. A load's slowest step is the key index
//! doubling (`Index::put`), which a piece does not split.
//!
//! The streams: a group of 10,000 or 100,000 streams and no rows, each
//! with one kept answer: the open's time and each step of the cut's
//! streams' pass, which copies them a piece at a time.
//!
//! Then the piece's size: the cut of 1,000,000 rows of each form read with
//! pieces of 128 rows (8 KiB) and walks of 512 places, [`PIECE`] as picked,
//! and of 256 rows (16 KiB) and walks of 1,024, its value before, each
//! step's median, 99th percentile and most over three rounds: [`PIECE`] is
//! picked by its steps' 99th percentile, the slowest step quoted beside
//! it.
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
use wire::snapshot::{put_snapshot, read, Answer, Row, Snapshot, Stream, HAS_VERSION};
use wire::tape;
use wire::value::{put_value, Value};
use wire::Version;

const OPTS: GroupOpts = GroupOpts { resource: [5; 16], group: 1, slots: 4096, held: (0, 4096), key: Key::FIXED };

/// One row, owned.
type Owned = (Vec<u8>, Version, Vec<u8>);

/// A key's form: its 12 bytes after the partition, `row-` and eight
/// digits (`late`: a partition's keys share their first 14 bytes) or the
/// eight digits and `-row` (`early`: they differ inside the first 14).
#[derive(Clone, Copy, Debug)]
enum Form {
    Late,
    Early,
}

/// `n` rows in a seeded shuffle: their keys, of `form`, versions 1 to `n`
/// and values.
fn rows(n: u32, form: Form) -> Vec<Owned> {
    let mut out: Vec<Owned> = (0..n)
        .map(|i| {
            let mut key = Vec::new();
            let row = match form {
                Form::Late => format!("row-{i:08}"),
                Form::Early => format!("{i:08}-row"),
            };
            put_steps(&mut key, &[Step::Text(&format!("p{:02}", i % 64)), Step::Text(&row)]);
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
/// sequences sum to `n`, and no stream.
fn file(rows: &[Owned], n: u64) -> Vec<u8> {
    file_with(rows, n, &[])
}

/// A snapshot file of `rows` and `streams`.
fn file_with(rows: &[Owned], n: u64, streams: &[Stream]) -> Vec<u8> {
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
        streams,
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
    group_with(rows, &[])
}

/// A group holding `rows` and `streams`.
fn group_with(rows: &[Owned], streams: &[Stream]) -> (Group, Chunks) {
    let head = file_with(&[], u64::try_from(rows.len()).unwrap().max(1), streams);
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
/// step: the rows handed out, each step's time, the first pass's and the
/// second's apart, and the most room the cut and the piece held after a
/// step.
fn cut(g: &Group, c: &Chunks, size: Size, piece: &mut Piece, steps: &mut Steps) -> (u64, u64) {
    let mut cut = Cut::open(g);
    let (mut rows, mut most) = (0u64, cut.room() + piece.room());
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
        most = most.max(cut.room() + piece.room());
        black_box(&piece);
        if done {
            break;
        }
    }
    (rows, most)
}

/// The whole snapshot file of `g`, cut in pieces of [`PIECE`].
fn snapshot(g: &Group, c: &Chunks) -> Vec<u8> {
    let mut cut = Cut::open(g);
    let mut all = Piece::new();
    while !cut.piece(g, c, PIECE, &mut all) {}
    let owned: Vec<Owned> = all.rows().map(|r| (r.key.to_vec(), r.version, r.bytes.to_vec())).collect();
    file(&owned, g.applied())
}

/// `a / b` with two places, of hundredths.
fn hundredths(a: u128, b: u128) -> u128 {
    a * 100 / b.max(1)
}

/// Hundredths as a number with two places.
fn places(h: u128) -> String {
    format!("{}.{:02}", h / 100, h % 100)
}

/// Rows a second.
fn rate(rows: u64, ns: u128) -> String {
    places(u128::from(rows) * 100_000 / ns.max(1))
}

/// Bytes, as MB with one place.
fn mb(bytes: u64) -> String {
    format!("{}.{} MB", bytes / 1_000_000, bytes % 1_000_000 / 100_000)
}

/// The median.
fn median(mut v: Vec<u128>) -> u128 {
    v.sort_unstable();
    v[v.len() / 2]
}

/// Rounds of each reading.
const ROUNDS: usize = 7;

fn reading(n: u32, form: Form) {
    let all = rows(n, form);
    let keys: u64 = all.iter().map(|r| r.0.len() as u64).sum();
    let (g, c) = group(&all);
    let file = snapshot(&g, &c);
    let n64 = u64::from(n);
    let owned: Vec<Owned> =
        read(&file).unwrap().rows().map(|r| (r.key.to_vec(), r.version, r.bytes.to_vec())).collect();
    let s = read(&file).unwrap();
    let mut piece = Piece::new();
    let mut steps = Steps::default();
    let mut load_steps = Vec::new();
    let mut out = Vec::with_capacity(file.len());
    let (mut cuts, mut loads, mut writes, mut reads) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let (mut cut_ratios, mut load_ratios) = (Vec::new(), Vec::new());
    let mut most = 0u64;
    for _ in 0..ROUNDS {
        // The cut.
        let start = Instant::now();
        let (rows, room) = cut(&g, &c, PIECE, &mut piece, &mut steps);
        let cut_ns = start.elapsed().as_nanos();
        assert_eq!(rows, n64);
        most = most.max(room);
        // The writer.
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
        let write_ns = start.elapsed().as_nanos();
        black_box(&out);
        // The load.
        let mut x = common::group(&OPTS);
        let mut cx = Chunks::new();
        let mut it = s.rows();
        let start = Instant::now();
        let mut load = Load::begin(&mut x, &s);
        loop {
            let t = Instant::now();
            let done = load.piece(&mut x, &mut cx, &mut it, PIECE);
            load_steps.push(u64::try_from(t.elapsed().as_nanos()).unwrap());
            if done {
                break;
            }
        }
        let load_ns = start.elapsed().as_nanos();
        assert_eq!(load.rows(), n64);
        black_box(&x);
        drop(x);
        // The reader.
        let start = Instant::now();
        let r = read(black_box(&file)).unwrap();
        let walked = r.rows().fold(0u64, |a, r| a + (r.version.seq() & 1));
        let read_ns = start.elapsed().as_nanos();
        black_box(walked);
        cut_ratios.push(hundredths(cut_ns, write_ns));
        load_ratios.push(hundredths(load_ns, read_ns));
        cuts.push(cut_ns);
        loads.push(load_ns);
        writes.push(write_ns);
        reads.push(read_ns);
    }
    println!("{n} rows, keys {form:?}, {} bytes of file, {ROUNDS} rounds", file.len());
    println!(
        "  cut:  {} M rows/s; first pass {}, second {}; room at most {} ({} bytes a row; the keys {})",
        rate(n64, median(cuts)),
        spread(&mut steps.walk),
        spread(&mut steps.merge),
        mb(most),
        most / n64,
        mb(keys)
    );
    println!("  load: {} M rows/s; steps {}", rate(n64, median(loads)), spread(&mut load_steps));
    println!(
        "  yardsticks: writer {} M rows/s, reader and walk {} M rows/s; median ratios: cut / writer {}, load / reader {}",
        rate(n64, median(writes)),
        rate(n64, median(reads)),
        places(median(cut_ratios)),
        places(median(load_ratios))
    );
}

/// The streams: a group of `n` streams and no row, each with one kept
/// answer, cut: the open's time and the streams' pass's steps.
fn streams_reading(n: u32) {
    let streams: Vec<Stream> = (0..n)
        .map(|i| Stream {
            slot: u16::try_from(i % 4096).unwrap(),
            stream: 100 + u64::from(i / 4096),
            high: 1,
            floor: 1,
            answers: vec![Answer {
                number: 1,
                index: 1,
                code: 0,
                skipped: false,
                position: Some((HAS_VERSION, Version::new(0, 1).unwrap())),
            }],
        })
        .collect();
    let mut sorted = streams;
    sorted.sort_by_key(|s| (s.slot, s.stream));
    let (g, c) = group_with(&[], &sorted);
    let mut opens = Vec::new();
    let mut steps = Vec::new();
    let mut piece = Piece::new();
    for _ in 0..ROUNDS {
        let start = Instant::now();
        let mut cut = Cut::open(&g);
        opens.push(start.elapsed().as_nanos());
        loop {
            let t = Instant::now();
            let done = cut.piece(&g, &c, PIECE, &mut piece);
            steps.push(u64::try_from(t.elapsed().as_nanos()).unwrap());
            if done {
                break;
            }
        }
        assert_eq!(cut.tables().streams().len(), sorted.len());
        black_box(&cut);
    }
    println!(
        "{n} streams: the open {} us (median of {ROUNDS}), each step of the cut {}",
        median(opens) / 1_000,
        spread(&mut steps)
    );
}

#[test]
#[ignore = "a timed reading: run it alone"]
fn snapshot_cut_and_load_speed() {
    for form in [Form::Late, Form::Early] {
        reading(10_000, form);
        reading(1_000_000, form);
    }
    streams_reading(10_000);
    streams_reading(100_000);
    sizes();
}

/// The piece's size, on the cut of 1,000,000 rows of each form: each
/// step's time over three rounds, the first pass's, the second's and all.
fn sizes() {
    for form in [Form::Late, Form::Early] {
        let all = rows(1_000_000, form);
        let (g, c) = group(&all);
        for size in [PIECE, Size { rows: 256, bytes: 16 << 10, places: 1024, keys: 64 << 10 }] {
            let mut piece = Piece::new();
            let mut times = Vec::new();
            let mut steps = Steps::default();
            for _ in 0..3 {
                let start = Instant::now();
                cut(&g, &c, size, &mut piece, &mut steps);
                times.push(start.elapsed().as_nanos());
            }
            let mut every: Vec<u64> = steps.walk.iter().chain(&steps.merge).copied().collect();
            println!(
                "keys {form:?}, pieces of {} rows or {} KiB, walks of {} places: cut {} M rows/s, {} steps a cut; first pass {}, second {}, every step {}",
                size.rows,
                size.bytes >> 10,
                size.places,
                rate(1_000_000, median(times)),
                every.len() / 3,
                spread(&mut steps.walk),
                spread(&mut steps.merge),
                spread(&mut every)
            );
        }
    }
}
