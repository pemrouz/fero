//! Slice 2's files and rows, timed: a reading, never a bar. Every number
//! it prints is provisional until the quiet machine reads it.
//!
//! Ignored in the suite: run it alone with
//! `cargo test --release -p wire --test speed_heal -- --ignored --nocapture`.

use core::hint::black_box;
use core::time::Duration;
use std::time::Instant;

use wire::change::{put_steps, Step};
use wire::file::Header;
use wire::rows::{put_any_row, Body, Change, Conf, MemberChange};
use wire::slot::SLOT_MASK;
use wire::snapshot::{self, Extra, Head, Own, Row, Rows, Tables};
use wire::tape::Group;
use wire::{Reader, Version};

const ROWS: u64 = 100_000;
const RUNS: usize = 7;

/// The median of `RUNS` timed runs, after one to warm.
fn median(mut run: impl FnMut()) -> Duration {
    run();
    let mut times: Vec<Duration> = (0..RUNS)
        .map(|_| {
            let t = Instant::now();
            run();
            t.elapsed()
        })
        .collect();
    times.sort();
    times[RUNS / 2]
}

/// One line: rows a second in thousands, bytes a second in MB, the time a
/// run.
#[allow(clippy::print_stdout)]
fn print(name: &str, rows: u64, bytes: u64, d: Duration) {
    let ns = d.as_nanos().max(1);
    let thousands = u128::from(rows) * 1_000_000 / ns;
    let mb = u128::from(bytes) * 1_000 / ns;
    println!("{name:<28} {thousands:>6} thousand rows/s, {mb:>5} MB/s, {} us a run", d.as_micros());
}

/// `ROWS` rows in a snapshot's order: a number partition each, a text value
/// of 40 bytes.
fn snapshot_rows() -> (Vec<Vec<u8>>, Vec<Vec<u8>>) {
    let mut made: Vec<(u16, Vec<u8>, Vec<u8>)> = (1..=ROWS)
        .map(|i| {
            let mut key = Vec::new();
            put_steps(&mut key, &[Step::Number(i)]);
            let slot = Reader::new(&key).steps().unwrap().slot(SLOT_MASK).unwrap();
            let mut value = vec![7];
            wire::text::put_text(&mut value, &format!("{i:040}"));
            (slot, key, value)
        })
        .collect();
    made.sort();
    made.into_iter().map(|(_, k, v)| (k, v)).unzip()
}

#[test]
#[ignore = "a timed reading, run alone"]
fn snapshot_write_and_read() {
    let (keys, values) = snapshot_rows();
    let v = Version::new(1, 7).unwrap();
    let row = |(key, bytes)| (Row { key, version: v, bytes }, Extra::default());
    let rows: Vec<(Row<'_>, Extra)> =
        keys.iter().map(Vec::as_slice).zip(values.iter().map(Vec::as_slice)).map(row).collect();
    let h = Head {
        header: Header { epoch: 1, member: [9; 16] },
        own: Own::default(),
        group: Group { resource: [1; 16], group: 1 },
        index: 3,
        term: 1,
        offset: 1,
        voters: &[1, 2, 3],
        learners: &[],
        config_at: 0,
        cursor: &[(0, v)],
    };
    let mut out = Vec::new();
    snapshot::put_snapshot(&mut out, &h, rows.iter().copied(), [], &Tables::default());
    let size = out.len() as u64;
    let mut out = Vec::with_capacity(out.len());
    let write = median(|| {
        out.clear();
        snapshot::put_snapshot(&mut out, &h, rows.iter().copied(), [], &Tables::default());
    });
    print("snapshot write", ROWS, size, write);
    let read = median(|| {
        let x = snapshot::read(&out).unwrap();
        black_box(x);
    });
    print("snapshot read (check)", ROWS, size, read);
    let x = snapshot::read(&out).unwrap();
    let walk = median(|| {
        let n = Rows::new(x.rows).count();
        black_box(n);
    });
    print("snapshot rows (walk)", ROWS, size, walk);
}

const GROUP: Group = Group { resource: [1; 16], group: 1 };

#[test]
#[ignore = "a timed reading, run alone"]
fn slice_2_rows_write_and_read() {
    let batch = vec![0xab; 200];
    let bodies = [
        Body::Member { index: 7, term: 3, change: Conf::Simple(MemberChange { change: Change::Voter, peer: 9 }) },
        Body::Repair { index: 6, term: 3, batch: &batch },
    ];
    for (name, body) in ["member change", "repair"].iter().zip(&bodies) {
        let mut one = Vec::new();
        put_any_row(&mut one, 1, &GROUP, body);
        let size = one.len() as u64 * ROWS;
        let mut out = Vec::with_capacity(one.len() * usize::try_from(ROWS).unwrap());
        let write = median(|| {
            out.clear();
            for chain in 0..ROWS {
                put_any_row(&mut out, chain, &GROUP, body);
            }
        });
        print(&format!("row write, {name}"), ROWS, size, write);
        let read = median(|| {
            let mut r = Reader::new(&out);
            let mut n = 0u64;
            while let Ok(row) = r.any_journal_row() {
                n += row.chain;
            }
            black_box(n);
        });
        print(&format!("row read, {name}"), ROWS, size, read);
    }
}
