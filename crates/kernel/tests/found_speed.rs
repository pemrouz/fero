//! Founding's timed reading (spec/HEAL.md 2.3, "As built in the kernel";
//! step G5's founding parts). A reading, never a bar: every number it
//! prints is provisional until the quiet machine reads it.
//!
//! A founding runs once a resource, so its entries cost little in a
//! server's life; the reading is here so that a slip shows, and so that
//! the size of a first entry is known. The cases:
//! - `entry`: the home group's first entry, for 1, 16, 256 and 4,096
//!   groups, with no seed and with a seed of 4,096 rows (one a slot, each
//!   a row of an 8-byte value, in the order of their keys, so in no order
//!   of slots), whose home share is 4,096 / groups rows.
//!   Printed in microseconds an entry, with its bytes and its records;
//! - `opening`: each other group's opening entry in turn, with that seed;
//! - `check`: the founding check, for 16, 256 and 4,096 groups with that
//!   seed;
//! - `seed`: the seed's index, 4,096 rows read and sorted by slot;
//! - `born`: the born check, over a list of the six frames;
//! - `step`: the opener's step, the one-box path from the open to the
//!   open with the id (an open and four answers), opener after opener; and
//!   `tick`, a tick of an opener that looks across boxes.
//!
//! The yardsticks. For an entry with no seed, `wire`'s read of the same
//! entry's records, one at a time, each as a system record or a record:
//! the same bytes walked once. For an entry with the seed and an opening,
//! whose seed rows are copied, not read, a copy of the same bytes into the
//! same buffer, record by record: a strict read does other work than the
//! case *(since G5's founding review, which found the read the wrong
//! yardstick there)*. For the check, the entries it measures: the first
//! entry and every opening of the same founding. For the seed's index,
//! `wire`'s read of the seed, which the index does too. For the born check
//! and the opener, a check has no
//! read to stand beside it, so its yardstick is the floor of a lookup: one
//! index into a plain list a call. Each run of a case is timed right after
//! a run of its yardstick, so a swing of the shared box moves both, and
//! the line prints the median of 5 of each and the median of the 5
//! ratios. Before the 5, the case and the yardstick run in turn until the
//! case's time holds within 5 % from one run to the next (at most 30
//! runs). Inputs go through `black_box`, so none is worked out ahead.
//!
//! With the `tally` feature the seed lines print the room its index holds
//! (`Seed::room`).
//!
//! Ignored in the suite: run it alone with
//! `cargo test --release -p kernel --features tally --test found_speed -- --ignored --nocapture`.

#![allow(clippy::print_stdout)]

extern crate alloc;

mod founds;

use core::hint::black_box;
use std::time::Instant;

use founds::{founding, home_of, numbers_by_slot, row_of, OPTS};
use kernel::found::{born, check, first_entry, opening, Dir, Frame, Held, In, Opener, Seed};
use wire::{Keys, Reader, Refused};

/// About how many records a run of an entry case makes, and how many calls
/// a run of a check case makes.
const RECORDS: u64 = 1_000_000;

/// Tenths of a nanosecond a call.
fn tenths(start: Instant, calls: u64) -> u128 {
    start.elapsed().as_nanos() * 10 / u128::from(calls.max(1))
}

/// Tenths as a number with one place.
fn shown(tenths: u128) -> String {
    format!("{}.{}", tenths / 10, tenths % 10)
}

/// The median of a list.
fn median(mut v: Vec<u128>) -> u128 {
    v.sort_unstable();
    v[v.len() / 2]
}

/// What one case read: its median time a call, the yardstick's, the
/// median of the runs' ratios in hundredths, and the warm runs it took.
struct Read {
    case: u128,
    yard: u128,
    ratio: u128,
    warmed: u32,
}

/// `case` and `yard`, each giving its calls: runs of each in turn until
/// the case holds within 5 %, then 5 timed pairs.
fn time(case: &mut dyn FnMut() -> u64, yard: &mut dyn FnMut() -> u64) -> Read {
    let run = |f: &mut dyn FnMut() -> u64| {
        let start = Instant::now();
        let calls = f();
        tenths(start, calls)
    };
    let mut last = u128::MAX;
    let mut warmed = 0;
    while warmed < 30 {
        black_box(run(yard));
        let took = run(case);
        warmed += 1;
        if warmed >= 3 && took.abs_diff(last) * 20 <= last {
            break;
        }
        last = took;
    }
    let (mut cases, mut yards, mut ratios) = (Vec::new(), Vec::new(), Vec::new());
    for _ in 0..5 {
        let y = run(yard).max(1);
        let took = run(case);
        cases.push(took);
        yards.push(y);
        ratios.push(took * 100 / y);
    }
    Read { case: median(cases), yard: median(yards), ratio: median(ratios), warmed }
}

/// `wire`'s read of an entry's records, one at a time: each a system
/// record or, refused as one, a record. Gives how many.
fn read_all(entry: &[u8], keys: &mut Keys) -> u64 {
    let mut r = Reader::new(entry);
    let mut n = 0;
    while !r.is_done() {
        let mut one = r;
        match one.system_record() {
            Ok(s) => {
                black_box(s);
                let len = r.varint().unwrap();
                r.take(len).unwrap();
            }
            Err(Refused::BadKind) => {
                black_box(r.record(keys).unwrap());
            }
            Err(e) => panic!("an entry's record: {e:?}"),
        }
        n += 1;
    }
    n
}

/// Where each record of an entry starts and ends, as `read_all` walks it.
fn bounds(entry: &[u8], keys: &mut Keys) -> Vec<(usize, usize)> {
    let mut r = Reader::new(entry);
    let mut out = Vec::new();
    while !r.is_done() {
        let start = entry.len() - r.rest().len();
        let mut one = r;
        match one.system_record() {
            Ok(_) => {
                let len = r.varint().unwrap();
                r.take(len).unwrap();
            }
            Err(Refused::BadKind) => {
                r.record(keys).unwrap();
            }
            Err(e) => panic!("an entry's record: {e:?}"),
        }
        out.push((start, entry.len() - r.rest().len()));
    }
    out
}

/// A copy of an entry's bytes into `out`, record by record, as the entry
/// is made. Gives how many.
fn copy_all(entry: &[u8], bounds: &[(usize, usize)], out: &mut Vec<u8>) -> u64 {
    out.clear();
    for &(a, b) in bounds {
        out.extend_from_slice(&entry[a..b]);
    }
    black_box(out.len());
    bounds.len() as u64
}

/// The seed: a row in every slot, an 8-byte value each, in the order of
/// their keys, so the slots come in no order.
fn seed_bytes() -> Vec<u8> {
    let mut numbers = numbers_by_slot();
    numbers.sort_unstable();
    let mut bytes = Vec::new();
    for (k, n) in (0u64..).zip(numbers) {
        bytes.extend(row_of(n, &k.to_be_bytes()));
    }
    bytes
}

fn line(name: &str, what: &str, r: &Read, yard: &str, tail: &str) {
    println!(
        "{name:<8} {what:<22} {:>9} ns a call  {yard} {:>8} ns  {}.{:02} of it  warm runs {:>2}{tail}",
        shown(r.case),
        shown(r.yard),
        r.ratio / 100,
        r.ratio % 100,
        r.warmed
    );
}

#[test]
#[ignore = "a timed reading: run alone, see the file's head"]
fn speed() {
    let bytes = seed_bytes();
    let full = Seed::new(&bytes).unwrap();
    let none = Seed::none();
    for groups in [1u16, 16, 256, 4_096] {
        let f = founding(groups);
        for (seeded, seed) in [("no seed", &none), ("4,096 seed rows", &full)] {
            let mut out = Vec::new();
            let records = u64::from(first_entry(&f, seed, &mut out).unwrap());
            let size = out.len();
            let entries = (RECORDS / records).max(1);
            let entry = out.clone();
            let mut keys = Keys::new();
            let cut = bounds(&entry, &mut keys);
            let copy = seeded != "no seed";
            let mut copied = Vec::new();
            let r = time(
                &mut || {
                    for _ in 0..entries {
                        out.clear();
                        black_box(first_entry(black_box(&f), seed, &mut out).unwrap());
                    }
                    entries
                },
                &mut || {
                    for _ in 0..entries {
                        if copy {
                            black_box(copy_all(black_box(&entry), &cut, &mut copied));
                        } else {
                            black_box(read_all(black_box(&entry), &mut keys));
                        }
                    }
                    entries
                },
            );
            let tail =
                format!("  {size} bytes, {records} records, {} ns a record", shown(r.case / u128::from(records)));
            let yard = if copy { "a copy" } else { "a read" };
            line("entry", &format!("{groups} groups, {seeded}"), &r, yard, &tail);
        }
        if groups > 1 {
            let mut first = Vec::new();
            first_entry(&f, &full, &mut first).unwrap();
            let h = home_of(&first).unwrap();
            let mut out = Vec::new();
            let mut sizes = 0;
            let mut openings = Vec::new();
            for g in 1..groups {
                out.clear();
                opening(&h, g, &full, &mut out).unwrap();
                sizes += out.len();
                openings.push(out.clone());
            }
            let calls = u64::from(groups - 1);
            let rounds = (RECORDS / (calls + 4_096)).max(1);
            let mut keys = Keys::new();
            let cuts: Vec<Vec<(usize, usize)>> = openings.iter().map(|o| bounds(o, &mut keys)).collect();
            let mut copied = Vec::new();
            let r = time(
                &mut || {
                    for _ in 0..rounds {
                        for g in 1..groups {
                            out.clear();
                            black_box(opening(&h, black_box(g), &full, &mut out).unwrap());
                        }
                    }
                    rounds * calls
                },
                &mut || {
                    for _ in 0..rounds {
                        for (o, cut) in openings.iter().zip(&cuts) {
                            black_box(copy_all(black_box(o), cut, &mut copied));
                        }
                    }
                    rounds * calls
                },
            );
            let tail = format!("  {} bytes an opening", sizes / usize::from(groups - 1));
            line("opening", &format!("{groups} groups, 4,096 seed rows"), &r, "a copy", &tail);

            // The founding check, beside the entries it measures.
            let rounds = (RECORDS / (u64::from(groups) * 4 + 4_096)).max(1);
            let r = time(
                &mut || {
                    for _ in 0..rounds {
                        black_box(check(black_box(&f), &full)).unwrap();
                    }
                    rounds
                },
                &mut || {
                    for _ in 0..rounds {
                        out.clear();
                        black_box(first_entry(black_box(&f), &full, &mut out).unwrap());
                        for g in 1..groups {
                            out.clear();
                            black_box(opening(&h, black_box(g), &full, &mut out).unwrap());
                        }
                    }
                    rounds
                },
            );
            line("check", &format!("{groups} groups, 4,096 seed rows"), &r, "the entries", "");
        }
    }

    // The seed's index.
    let mut keys = Keys::new();
    let r = time(
        &mut || {
            for _ in 0..100 {
                black_box(Seed::new(black_box(&bytes)).unwrap());
            }
            100
        },
        &mut || {
            for _ in 0..100 {
                black_box(read_all(black_box(&bytes), &mut keys));
            }
            100
        },
    );
    line("seed", "4,096 rows", &r, "a read", &room(&full));

    // The born check, and its floor: an index into a list a call.
    let frames = [Frame::Entries, Frame::Heartbeat, Frame::ReadIndex, Frame::First, Frame::Chunk, Frame::Other];
    let words: Vec<u64> = (0..6).collect();
    let r = time(
        &mut || {
            let mut k = 0;
            for t in 0..RECORDS {
                k = if k == 5 { 0 } else { k + 1 };
                black_box(born(
                    black_box(frames[k]),
                    black_box(t & 3),
                    black_box(t & 1),
                    black_box(Some(1)),
                    black_box(true),
                    black_box(true),
                ));
            }
            RECORDS
        },
        &mut || {
            let mut k = 0;
            for _ in 0..RECORDS {
                k = if k == 5 { 0 } else { k + 1 };
                black_box(words[black_box(k)]);
            }
            RECORDS
        },
    );
    line("born", "six frames by turns", &r, "an index", "");

    // The opener's step on one box: open, written, stored, founded, kept.
    let mut now = 0u64;
    let r = time(
        &mut || {
            let openers = RECORDS / 5;
            for k in 0..openers {
                now += 1;
                let c = [u8::try_from(k & 0x7f).unwrap() | 1; 16];
                let (mut o, _) =
                    Opener::open(now, black_box(Dir::Nothing), Held::Nothing, true, Ok(()), black_box(c), OPTS);
                black_box(o.step(now, black_box(In::Written(c))));
                black_box(o.step(now, black_box(In::Stored(c))));
                black_box(o.step(now, black_box(In::Founded)));
                black_box(o.step(now, black_box(In::Kept(c))));
            }
            openers * 5
        },
        &mut || {
            let mut k = 0;
            for _ in 0..RECORDS {
                k = if k == 5 { 0 } else { k + 1 };
                black_box(words[black_box(k)]);
            }
            RECORDS
        },
    );
    line("step", "one box, open to open", &r, "an index", "");

    // A tick of an opener that looks across boxes, 1 ms apart.
    let (mut o, _) = Opener::open(0, Dir::Nothing, Held::Nothing, false, Ok(()), [7; 16], OPTS);
    let mut now = 0u64;
    let r = time(
        &mut || {
            for _ in 0..RECORDS {
                now += 1;
                black_box(o.step(black_box(now), black_box(In::Tick)));
            }
            RECORDS
        },
        &mut || {
            let mut k = 0;
            for _ in 0..RECORDS {
                k = if k == 5 { 0 } else { k + 1 };
                black_box(words[black_box(k)]);
            }
            RECORDS
        },
    );
    line("tick", "across boxes, 1 ms", &r, "an index", "");
}

#[cfg(feature = "tally")]
fn room(s: &Seed<'_>) -> String {
    format!("  its index {} bytes", s.room())
}

#[cfg(not(feature = "tally"))]
fn room(_: &Seed<'_>) -> String {
    String::new()
}
