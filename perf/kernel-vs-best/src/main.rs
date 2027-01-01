//! The kernel against best: the timed relative pins of
//! crates/kernel/DESIGN.md 5.6.
//!
//! First comes the store frame, which PK8 and the cold form still read:
//! find and set on known keys (DESIGN 5.6), a step of 256 whole-row sets,
//! each key hashed, found in the key index and compared with its place's
//! key, then the whole value and its version set. Four forms run that
//! frame on the same asks, in turn, round after round:
//!
//! - `words`: the kernel's store, places in words (`kernel::Place`). Its
//!   step hashes the 256 keys first, then touches their index entries, then
//!   both cache lines of their places, before it finds and sets: the
//!   warming DESIGN 2.5 puts inside the judge's `Input::Asks`, and that
//!   best's `find_all` does;
//! - `bytes`: the same store and the same step, with places in bytes
//!   (`place_bytes`), for PK8;
//! - `best`: best's `Store2`, driven through its public pieces
//!   `Rows::find_all` and `Rows::apply_ops`, notices off, keys hashed first
//!   (`warm_mode` 1, best's stacked form);
//! - `cold`: `words` with no warming, each record hashed, found and set in
//!   turn, on a store of its own. It has no bar: it says what the warming
//!   is worth here.
//!
//! Each form has its own store, so no form starts on places another form
//! has just brought into the cache.
//!
//! PK8 is `words` minus `bytes`, nanoseconds a record, its bar 48, taken
//! round by round; the median of the rounds is the reading. `words` over
//! `best` is a reading with no bar, so a later run can say what the store
//! alone moved. Every timed number is provisional until the quiet machine
//! (V5-41).
//!
//! After the timed rounds come counted readings, the same on every machine:
//! `wire::value::equals` on wide and deep rows out of order against their
//! strict read (timed, but a ratio of two runs in turn), against the
//! owner's bar of 5 (V5-70), how keys spread over the key index's 64
//! tables, and the memory a burst of long rows leaves.
//!
//! Then PK1, its bar 1.8: the kernel's whole leader step through its door,
//! part by part, at 1, 8 and 64 writers, against best's whole step through
//! its matching public pieces, both taking each step (`step.rs`). The bar
//! holds at each count.
//!
//! Last, PK5, PK2, PK3, PK4 and PK6 (`step.rs`, DESIGN 5.6): the CRC alone
//! over PK1's sealed batches; PK1's frame at 10,000 rows, against the same
//! bar; the whole step with field writes on rows of two fields; a
//! follower's apply from bytes against best's; and the apply four batches
//! late against the apply at once. PK3 to PK6 are pinned from their first
//! green reading (V5-47); each line is a verdict against its bar, as PK8's
//! is.
//!
//! `kernel-vs-best count <side> <writers> <steps> [rows] [names]` runs one
//! side of PK1's frame alone, untimed, for cachegrind's counts (PK2's with
//! rows 10000), or with `kernel-client`
//! or `best-client` that side's client alone (the README). `follower` and
//! `follower-leader` run PK4's frame the same way, a follower's apply from
//! bytes and take with its leader, or the leader alone after the round
//! (`step.rs`). With `names`, a kernel side's writes are each under one of
//! that many locks (spec/SURFACE.md 5.16).

mod equals_cases;
mod step;

use std::fs;
use std::hint::black_box;
use std::process::ExitCode;
use std::slice;
use std::time::{Duration, Instant};

use best::kernel::Op;
use best::rows::Rows;
use best::store2::Store2;
use kernel::chunks::CHUNK;
use kernel::index::{self, Id, Key, TABLES, TABLE_BITS};
use kernel::{Big, Chunks, Index, KeyWords, Share};
use place_bytes::{ChunksBytes, ShareBytes};
use wire::value::{equals, equals_in};
use wire::{Keys, Reader, Version};

/// The key the bench's key indexes hash by: the tests' fixed key, as the
/// kernel's step frames hand in (kernel DESIGN 7.2).
const KEY: Key = Key::FIXED;

/// Rows in each store, as PK1 asks.
const ROWS: u32 = 1_000_000;
/// Asks a step: best's step size.
const STEP: usize = 256;
/// Steps a round, for each form.
const STEPS: usize = 2_000;
/// Records a round, for each form.
const RECORDS: u64 = (STEP * STEPS) as u64;
/// Timed rounds. Odd, so the median is one round's.
const ROUNDS: usize = 21;
/// PK1's bar, in thousandths: at most 1.8 times best's time a record.
const PK1_BAR: i64 = 1_800;
/// PK3's bar, in thousandths of best's field write; PK4's, in thousandths
/// of best's apply of a record; PK5's, in picoseconds a record; PK6's, in
/// thousandths of the apply with the commit at once. Each is pinned from
/// its first green reading, the highest of three kept runs,
/// and only tightens (DESIGN 5.6, V5-47).
const PK3_BAR: Option<i64> = Some(2_437);
const PK4_BAR: Option<i64> = Some(4_278);
const PK5_BAR: Option<i64> = Some(32_200);
const PK6_BAR: Option<i64> = Some(1_268);
/// PK8's bar, in picoseconds a record: at most 48 ns more than bytes.
const PK8_BAR: i64 = 48_000;
/// The owner's bar (V5-70), in thousandths: `equals` at most 5 times the
/// strict read of the same value.
const EQUALS_BAR: i64 = 5_000;

/// The forms, in the order of round 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Form {
    Words,
    Bytes,
    Best,
    Cold,
}

const FORMS: [Form; 4] = [Form::Words, Form::Bytes, Form::Best, Form::Cold];

impl Form {
    fn name(self) -> &'static str {
        match self {
            Form::Words => "words",
            Form::Bytes => "bytes",
            Form::Best => "best",
            Form::Cold => "cold",
        }
    }
}

/// Every ask of a round, built before any clock starts: each record's key
/// and value as spans of one buffer, its version, and its row's number.
#[derive(Debug)]
struct Asks {
    src: Vec<u8>,
    keys: Vec<(usize, usize)>,
    values: Vec<(usize, usize)>,
    versions: Vec<Version>,
    rows: Vec<u32>,
}

/// The kernel's store parts, places in words.
#[derive(Debug)]
struct Words {
    chunks: Chunks,
    share: Share,
    index: Index,
    big: Big,
}

/// The same parts, places in bytes.
#[derive(Debug)]
struct Bytes {
    chunks: ChunksBytes,
    share: ShareBytes,
    index: Index,
    big: Big,
}

/// The four forms' stores: one each.
#[derive(Debug)]
struct Stores<'a> {
    words: &'a mut Words,
    cold: &'a mut Words,
    bytes: &'a mut Bytes,
    best: &'a mut Store2,
}

/// Scratch the frames reuse, so a timed step allocates nothing.
#[derive(Debug, Default)]
struct Scratch {
    hashes: Vec<u32>,
    rows: Vec<u32>,
}

fn main() -> ExitCode {
    // CP6: the bench runs the kernel as it ships, or does not build.
    const { assert!(!kernel::SWITCHED, "CP6: the bench runs with the kernel's switch off") };
    const { assert!(!kernel::TALLIED, "CP6: the bench runs with the kernel's tally off") };
    if let Some(code) = count_mode() {
        return code;
    }
    println!("kernel-vs-best: step B9a, PK1 on the whole step (crates/kernel/DESIGN.md 5.6)");
    println!(
        "kernel: switch off, tally off (CP6); best: keys hashed first, no huge pages asked, notices off in the store \
         frame and on, lean, in PK1's"
    );
    println!("box: {} cores, load {}", cores(), load());
    println!(
        "store frame: {ROWS} rows; {STEP} whole-row sets a step, {STEPS} steps a round ({RECORDS} records); \
         {ROUNDS} rounds, the forms in turn"
    );

    let made = Instant::now();
    let (asks, mut ops) = build_asks();
    let mut words = fill_words(ROWS);
    let mut cold = fill_words(ROWS);
    let mut bytes = fill_bytes(ROWS);
    let mut best = Store2::with_capacity(ROWS as usize);
    best.fill(ROWS);
    best.notify = false;
    best.warm_mode = 1;
    let mut scratch = Scratch::default();
    println!("made: asks and four stores in {} ms (not timed)", made.elapsed().as_millis());

    // One untimed round of each form, then every row compared: the forms
    // must agree before their times mean anything.
    for f in FORMS {
        run(
            f,
            &asks,
            &mut ops,
            &mut Stores { words: &mut words, cold: &mut cold, bytes: &mut bytes, best: &mut best },
            &mut scratch,
        );
    }
    check_agree(&words, &bytes, &best);
    check_agree(&cold, &bytes, &best);
    println!("check: after a round of each form, all {ROWS} rows agree in value and version");

    let mut times: Vec<[u64; 4]> = Vec::with_capacity(ROUNDS);
    for r in 0..ROUNDS {
        let mut t = [0u64; 4];
        for k in 0..FORMS.len() {
            let at = (r + k) % FORMS.len();
            let mut st = Stores { words: &mut words, cold: &mut cold, bytes: &mut bytes, best: &mut best };
            t[at] = run(FORMS[at], &asks, &mut ops, &mut st, &mut scratch);
        }
        println!(
            "round {r:2}: {}",
            FORMS
                .iter()
                .zip(t)
                .map(|(f, ns)| format!("{} {}", f.name(), ns_of(ps_a_record(ns))))
                .collect::<Vec<_>>()
                .join(", ")
        );
        times.push(t);
    }
    let (applied, _, refused) = best.counts();
    assert_eq!(refused, 0, "best refused a record");
    assert_eq!(applied, RECORDS * (ROUNDS as u64 + 1), "best applied every record");

    for (k, f) in FORMS.iter().enumerate() {
        let mut ps: Vec<i64> = times.iter().map(|t| ps_a_record(t[k])).collect();
        ps.sort_unstable();
        println!(
            "form {:5}: median {} a record (low {}, high {})",
            f.name(),
            ns_of(ps[ROUNDS / 2]),
            ns_of(ps[0]),
            ns_of(ps[ROUNDS - 1])
        );
    }
    let mut ok = true;
    let part = median(times.iter().map(|t| thousandths(t[0], t[2])).collect());
    let pk8 = median(times.iter().map(|t| ps_a_record(t[0]) - ps_a_record(t[1])).collect());
    let cold = median(times.iter().map(|t| thousandths(t[3], t[0])).collect());
    let pk8_ratio = median(times.iter().map(|t| thousandths(t[0], t[1])).collect());
    println!(
        "part frame, words over best: median {} times (no bar: PK1 is read on the whole step, below)",
        times_of(part)
    );
    ok &= verdict(
        &format!(
            "PK8 words minus bytes: median {} a record, {} times (bar {} more)",
            ns_of(pk8),
            times_of(pk8_ratio),
            ns_of(PK8_BAR)
        ),
        pk8 <= PK8_BAR,
    );
    println!("cold over words: median {} times (no bar: what warming is worth here)", times_of(cold));

    for c in equals_cases::cases() {
        ok &= equals_reading(&format!("{} equal", c.name), &c.a, &c.b, c.keys);
        ok &= equals_reading(&format!("{} unequal", c.name), &c.a, &c.changed, c.keys);
    }
    for n in [10_000, 1_000_000] {
        spread("u{i}", n, |i| format!("u{i}").into_bytes());
        spread("user:{i}", n, |i| format!("user:{i}").into_bytes());
        spread("{i:08}", n, |i| format!("{i:08}").into_bytes());
        let mut x = 0x2545_f491_4f6c_dd1d_u64;
        spread("uuid-like", n, |_| uuid_like(&mut x).into_bytes());
        // Counters as raw bytes: big-endian, as keys kept in order are,
        // and little-endian.
        spread("u64 be", n, |i| u64::from(i).to_be_bytes().to_vec());
        spread("u64 le", n, |i| u64::from(i).to_le_bytes().to_vec());
        spread("u32 be", n, |i| i.to_be_bytes().to_vec());
    }
    sizes(&words);
    long_burst();
    ok &= frames(&asks);
    println!("huge pages: system {}, this process {}", thp_mode(), anon_huge());
    if ok {
        println!("ok kernel-vs-best (timed numbers provisional: V5-41)");
        ExitCode::SUCCESS
    } else {
        println!(
            "FAIL kernel-vs-best: a reading above went over its bar, a finding to look into, never a reason to loosen"
        );
        ExitCode::FAILURE
    }
}

/// PK1 to PK6 (DESIGN 5.6), each frame after the one before, its stores
/// dropped before the next is made. Gives whether every bar holds.
fn frames(asks: &Asks) -> bool {
    use step::{first_green, follower_frame, lag_frame, whole, whole_verdicts, Shape, ROWS_PK2, WRITERS};
    let pk1 = whole("PK1", asks, ROWS, &WRITERS, Shape::Whole, 10);
    let mut ok = pk1.clock;
    ok &= whole_verdicts("PK1", "the kernel's whole step over best's", &pk1);
    ok &= first_green(
        "PK5",
        "the CRC alone over PK1's sealed batches at 1 writer",
        &format!("median {} a record", ns_of(pk1.crc)),
        pk1.crc,
        PK5_BAR,
        ns_of,
    );
    let pk2_asks = build_asks_over(ROWS_PK2).0;
    let pk2 = whole("PK2", &pk2_asks, ROWS_PK2, &WRITERS, Shape::Whole, 200);
    ok &= pk2.clock;
    ok &= whole_verdicts("PK2", &format!("the kernel's whole step over best's at {ROWS_PK2} rows"), &pk2);
    let pk3 = whole("PK3", asks, ROWS, &WRITERS[..1], Shape::Field, 10);
    ok &= pk3.clock;
    let r = pk3.ratios[0].1;
    ok &= first_green(
        "PK3",
        "field writes on 2-field rows, the kernel's whole step over best's at 1 writer",
        &format!("median {} times (rounds {} to {})", times_of(r.median), times_of(r.low), times_of(r.high)),
        r.median,
        PK3_BAR,
        times_of,
    );
    let r = follower_frame(asks);
    ok &= first_green(
        "PK4",
        "a follower's apply from bytes and take, the kernel's over best's",
        &format!("median {} times (rounds {} to {})", times_of(r.median), times_of(r.low), times_of(r.high)),
        r.median,
        PK4_BAR,
        times_of,
    );
    let r = lag_frame(asks);
    ok &= first_green(
        "PK6",
        "the apply 4 batches late over the apply at once, the kernel against itself",
        &format!("median {} times (rounds {} to {})", times_of(r.median), times_of(r.low), times_of(r.high)),
        r.median,
        PK6_BAR,
        times_of,
    );
    ok
}

/// Best's feeder's draw of rows (its `Feeder::make`), and its row values:
/// whole-row sets only, each with its own value.
fn build_asks() -> (Asks, Vec<Op>) {
    build_asks_over(ROWS)
}

/// The same draw over `rows` rows.
fn build_asks_over(rows: u32) -> (Asks, Vec<Op>) {
    let n = STEP * STEPS;
    let mut a = Asks {
        src: Vec::with_capacity(n * 48),
        keys: Vec::with_capacity(n),
        values: Vec::with_capacity(n),
        versions: Vec::with_capacity(n),
        rows: Vec::with_capacity(n),
    };
    let mut ops = Vec::with_capacity(n);
    let mut x: u32 = 0x9e37_79b9;
    let mut keys = Keys::new();
    for c in 0..n {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        let i = x % rows;
        let c64 = c as u64;
        let k0 = a.src.len();
        a.src.extend_from_slice(format!("u{i}").as_bytes());
        let v0 = a.src.len();
        best::value::put_row(&mut a.src, best::judge::value_of(c64, false));
        let v1 = a.src.len();
        // The bytes are a value as SHAPES 4 writes it, which the kernel holds.
        let mut r = Reader::new(&a.src[v0..v1]);
        assert!(r.value(&mut keys).is_ok() && r.is_done(), "a row's value reads strictly");
        let v = Version::new(0, c64 + 1).expect("a version");
        a.keys.push((k0, v0));
        a.values.push((v0, v1));
        a.versions.push(v);
        a.rows.push(i);
        ops.push(Op {
            batch: 0,
            slot: u32::MAX,
            typ: 0,
            nk: 1,
            seq: v.number(),
            key: (u32_of(k0), u32_of(v0)),
            field: (0, 0),
            val: (u32_of(v0), u32_of(v1)),
        });
    }
    (a, ops)
}

/// `u0` to `u{n-1}`, each `best::value::put_row(i)` at version 0: the rows
/// best's `fill` makes.
fn fill_words(n: u32) -> Words {
    let mut s = Words { chunks: Chunks::new(), share: Share::new(KEY), index: Index::new(KEY), big: Big::new() };
    let mut v = Vec::new();
    for i in 0..n {
        let key = format!("u{i}");
        v.clear();
        best::value::put_row(&mut v, i);
        let k = KeyWords::pack(key.as_bytes());
        let Words { chunks, big, .. } = &s;
        let found =
            s.index.find(index::hash(&KEY, key.as_bytes()), |id| is_row(id, |r| chunks.place(r).key_is(big, &k)));
        let Err(hole) = found else { panic!("u{i} twice") };
        // A key of one step.
        let row = s.share.give(&mut s.chunks, &s.big, &[1]);
        s.chunks.place_mut(row).make(&mut s.big, key.as_bytes(), &v, Version::ZERO, (Version::ZERO, true));
        s.index.put(hole, Id::Row(row));
    }
    s
}

/// The same rows, places in bytes.
fn fill_bytes(n: u32) -> Bytes {
    let mut s = Bytes { chunks: ChunksBytes::new(), share: ShareBytes::new(), index: Index::new(KEY), big: Big::new() };
    let mut v = Vec::new();
    for i in 0..n {
        let key = format!("u{i}");
        v.clear();
        best::value::put_row(&mut v, i);
        let Bytes { chunks, big, .. } = &s;
        let found = s
            .index
            .find(index::hash(&KEY, key.as_bytes()), |id| is_row(id, |r| chunks.place(r).key_is(big, key.as_bytes())));
        let Err(hole) = found else { panic!("u{i} twice") };
        let row = s.share.give(&mut s.chunks);
        s.chunks.place_mut(row).make(&mut s.big, key.as_bytes(), &v, Version::ZERO, (Version::ZERO, true));
        s.index.put(hole, Id::Row(row));
    }
    s
}

fn is_row(id: Id, is: impl FnOnce(u32) -> bool) -> bool {
    match id {
        Id::Row(r) => is(r),
        Id::Overlay(_) => false,
    }
}

/// Best's records, made before the clock with all but their slots, which
/// its `find_all` gives in the frame.
type Ops = Vec<Op>;

/// One round of `form` over every ask: its time.
fn run(form: Form, a: &Asks, ops: &mut Ops, st: &mut Stores<'_>, s: &mut Scratch) -> u64 {
    let at = Instant::now();
    match form {
        Form::Words => words_round(st.words, a, s),
        Form::Bytes => bytes_round(st.bytes, a, s),
        Form::Best => best_round(st.best, a, ops, s),
        Form::Cold => cold_round(st.cold, a),
    }
    nanos(at.elapsed())
}

// Each form's round is a function of its own, never inlined, so its timed
// loop is one piece of the built bench: `calls.mjs` reads the calls each
// place form makes there and nowhere else. Every form pays the same one
// call a round of 512,000 records.

#[inline(never)]
fn words_round(w: &mut Words, a: &Asks, s: &mut Scratch) {
    (0..STEPS).for_each(|k| words_step(w, a, k * STEP, s));
}

#[inline(never)]
fn bytes_round(b: &mut Bytes, a: &Asks, s: &mut Scratch) {
    (0..STEPS).for_each(|k| bytes_step(b, a, k * STEP, s));
}

#[inline(never)]
fn best_round(best: &mut Store2, a: &Asks, ops: &mut Ops, s: &mut Scratch) {
    (0..STEPS).for_each(|k| best_step(best, a, k * STEP, &mut ops[k * STEP..(k + 1) * STEP], s));
}

#[inline(never)]
fn cold_round(w: &mut Words, a: &Asks) {
    (0..STEPS).for_each(|k| cold_step(w, a, k * STEP));
}

/// The step's keys hashed first, then their index entries touched, then
/// both cache lines of their places, each for all keys before the next, so
/// the misses overlap: best's way 5d, with the kernel's own pieces. Changes
/// nothing.
fn warm<P>(index: &Index, place: P, a: &Asks, from: usize, s: &mut Scratch)
where
    P: Fn(u32) -> u64,
{
    s.hashes.clear();
    for &(k0, k1) in &a.keys[from..from + STEP] {
        s.hashes.push(index::hash(&KEY, &a.src[k0..k1]));
    }
    s.rows.clear();
    for &h in &s.hashes {
        s.rows.push(match index.find(h, |_| true) {
            Ok(Id::Row(r)) => r,
            _ => u32::MAX,
        });
    }
    let mut acc = 0;
    for &r in &s.rows {
        if r != u32::MAX {
            acc ^= place(r);
        }
    }
    black_box(acc);
}

fn words_step(w: &mut Words, a: &Asks, from: usize, s: &mut Scratch) {
    warm(&w.index, |r| w.chunks.place(r).word(4) ^ w.chunks.place(r).word(15), a, from, s);
    for k in 0..STEP {
        let (k0, k1) = a.keys[from + k];
        let key = KeyWords::pack(&a.src[k0..k1]);
        let Words { chunks, big, .. } = &*w;
        let found = w.index.find(s.hashes[k], |id| is_row(id, |r| chunks.place(r).key_is(big, &key)));
        let Ok(Id::Row(row)) = found else { panic!("a known key is found") };
        let (v0, v1) = a.values[from + k];
        let p = w.chunks.place_mut(row);
        p.set_value(&mut w.big, &a.src[v0..v1]);
        p.set_applied(a.versions[from + k], true);
    }
}

fn bytes_step(b: &mut Bytes, a: &Asks, from: usize, s: &mut Scratch) {
    warm(&b.index, |r| b.chunks.place(r).word(4) ^ b.chunks.place(r).word(15), a, from, s);
    for k in 0..STEP {
        let (k0, k1) = a.keys[from + k];
        let key = &a.src[k0..k1];
        let Bytes { chunks, big, .. } = &*b;
        let found = b.index.find(s.hashes[k], |id| is_row(id, |r| chunks.place(r).key_is(big, key)));
        let Ok(Id::Row(row)) = found else { panic!("a known key is found") };
        let (v0, v1) = a.values[from + k];
        let p = b.chunks.place_mut(row);
        p.set_value(&mut b.big, &a.src[v0..v1]);
        p.set_applied(a.versions[from + k], true);
    }
}

fn cold_step(w: &mut Words, a: &Asks, from: usize) {
    for k in from..from + STEP {
        let (k0, k1) = a.keys[k];
        let key = KeyWords::pack(&a.src[k0..k1]);
        let Words { chunks, big, .. } = &*w;
        let found = w.index.find(index::hash(&KEY, key.key()), |id| is_row(id, |r| chunks.place(r).key_is(big, &key)));
        let Ok(Id::Row(row)) = found else { panic!("a known key is found") };
        let (v0, v1) = a.values[k];
        let p = w.chunks.place_mut(row);
        p.set_value(&mut w.big, &a.src[v0..v1]);
        p.set_applied(a.versions[k], true);
    }
}

/// Best's frame: its `find_all`, the slots it found written into the step's
/// records (all else in them was made before the clock), and its
/// `apply_ops`.
fn best_step(best: &mut Store2, a: &Asks, from: usize, ops: &mut [Op], s: &mut Scratch) {
    best.find_all(&a.src, &a.keys[from..from + STEP], &mut s.hashes, &mut s.rows);
    for (op, &slot) in ops.iter_mut().zip(&s.rows) {
        op.slot = slot;
    }
    best.apply_ops(slice::from_ref(&a.src), ops);
}

/// Every row's value and version, in a words store, the bytes store and
/// best's, the same.
fn check_agree(w: &Words, b: &Bytes, best: &Store2) {
    let mut out = Vec::new();
    for i in 0..ROWS {
        let key = format!("u{i}");
        let k = KeyWords::pack(key.as_bytes());
        let found =
            w.index.find(index::hash(&KEY, key.as_bytes()), |id| is_row(id, |r| w.chunks.place(r).key_is(&w.big, &k)));
        let Ok(Id::Row(r)) = found else { panic!("words lost {key}") };
        let pw = w.chunks.place(r);
        let found = b.index.find(index::hash(&KEY, key.as_bytes()), |id| {
            is_row(id, |r| b.chunks.place(r).key_is(&b.big, key.as_bytes()))
        });
        let Ok(Id::Row(r)) = found else { panic!("bytes lost {key}") };
        let pb = b.chunks.place(r);
        let theirs = best.read(key.as_bytes()).expect("best holds the row");
        let v = pw.value(&w.big, &mut out);
        assert_eq!(v, theirs, "{key}: words and best differ");
        assert_eq!(pb.value(&b.big), theirs, "{key}: bytes and best differ");
        let ver = best.version(key.as_bytes()).expect("best's version");
        assert_eq!(pw.applied().number(), ver, "{key}: words' version");
        assert_eq!(pb.applied().number(), ver, "{key}: bytes' version");
        assert!(pw.here_applied() && pb.here_applied(), "{key}: here");
    }
}

/// `equals` on a case's pair, `a` against `b`, in its two forms:
/// `equals(a, b)`, with no room, and `equals_in(a, b, room)`, a `Keys`
/// kept for it across the calls. Each is timed in turn with the strict read
/// of `b` in its own warm room, `max(20, 2_000_000 / keys)` calls a block,
/// `keys` the keys in all of the value's objects; the reading is the median
/// of 15 rounds' ratios. One line a form.
fn equals_reading(name: &str, a: &[u8], b: &[u8], keys: u32) -> bool {
    let want = equals(a, b);
    let mut room = Keys::new();
    assert_eq!(equals_in(a, b, &mut room), want, "{name}: the two forms agree");
    assert_eq!(want, !name.ends_with("unequal"), "{name}: the pair is as named");
    let mut read = Keys::new();
    assert!(Reader::new(b).value(&mut read).is_ok(), "{name}: the strict read takes it");
    let reps = (2_000_000 / keys).max(20);
    let mut ok = true;
    for warm in [false, true] {
        let (mut ratios, mut eq, mut rd) = (Vec::new(), Vec::new(), Vec::new());
        for r in 0..15 {
            let mut t = [0u64; 2];
            for k in 0..2 {
                let at = (r + k) % 2;
                let start = Instant::now();
                for _ in 0..reps {
                    if at == 1 {
                        black_box(Reader::new(black_box(b)).value(&mut read).is_ok());
                    } else if warm {
                        black_box(equals_in(black_box(a), black_box(b), &mut room));
                    } else {
                        black_box(equals(black_box(a), black_box(b)));
                    }
                }
                t[at] = nanos(start.elapsed());
            }
            ratios.push(thousandths(t[0], t[1]));
            eq.push(i64_of(t[0] * 1000 / u64::from(reps)));
            rd.push(i64_of(t[1] * 1000 / u64::from(reps)));
        }
        let ratio = median(ratios);
        ok &= verdict(
            &format!(
                "equals, {name}, {}: median {} a call, the strict read {}, {} times (bar {})",
                if warm { "warm room" } else { "no room" },
                ns_of(median(eq)),
                ns_of(median(rd)),
                times_of(ratio),
                times_of(EQUALS_BAR)
            ),
            ratio <= EQUALS_BAR,
        );
    }
    ok
}

/// How `n` keys of one shape spread over the key index's 64 tables: the
/// tables left empty, and the fewest and most keys a table.
fn spread(shape: &str, n: u32, mut key: impl FnMut(u32) -> Vec<u8>) {
    let mut count = [0u32; TABLES as usize];
    for i in 0..n {
        count[(index::hash(&KEY, &key(i)) >> (32 - TABLE_BITS)) as usize] += 1;
    }
    let empty = count.iter().filter(|&&c| c == 0).count();
    let (low, high) = (count.iter().min().copied().unwrap_or(0), count.iter().max().copied().unwrap_or(0));
    println!(
        "spread {shape:9} {n:>9} keys: {empty:2} of {TABLES} tables empty; fewest {low}, most {high} a table (even {})",
        n / TABLES
    );
}

/// A uuid's text form from a seeded draw (splitmix64).
fn uuid_like(x: &mut u64) -> String {
    let mut next = || {
        *x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = *x;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    };
    let (p, q) = (next(), next());
    format!(
        "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
        p >> 32,
        (p >> 16) & 0xffff,
        p & 0xffff,
        q >> 48,
        q & 0xffff_ffff_ffff
    )
}

/// The memory the words store holds at a million rows: its chunks, and its
/// key index's slots.
fn sizes(w: &Words) {
    let slots: u64 = (0..TABLES).map(|t| u64::from(w.index.table(t).1)).sum();
    let (fewest, most) =
        (0..TABLES).map(|t| w.index.table(t).1).fold((u32::MAX, 0), |(lo, hi), s| (lo.min(s), hi.max(s)));
    println!(
        "sizes at {ROWS} rows: {} chunks of {CHUNK} places ({} MiB); the key index {} slots ({} MiB), {fewest} to {most} a table",
        w.chunks.count(),
        (u64::from(w.chunks.count()) * u64::from(CHUNK) * 128) >> 20,
        slots,
        (slots * 8) >> 20
    );
}

/// A burst of long rows: 10,000 rows set to 200 bytes, then back to 30.
/// What the region keeps after: each buffer goes on the free list with its
/// room (`kernel::Big`).
fn long_burst() {
    const N: u32 = 10_000;
    let mut w = fill_words(N);
    let long = vec![7u8; 200];
    let short = vec![7u8; 30];
    let mut room = 0u64;
    for pass in [&long, &short] {
        for i in 0..N {
            let key = format!("u{i}");
            let k = KeyWords::pack(key.as_bytes());
            let Words { chunks, big, .. } = &w;
            let found =
                w.index.find(index::hash(&KEY, key.as_bytes()), |id| is_row(id, |r| chunks.place(r).key_is(big, &k)));
            let Ok(Id::Row(r)) = found else { panic!("a known key") };
            let p = w.chunks.place_mut(r);
            p.set_value(&mut w.big, pass);
            if let (true, Some(n)) = (pass.len() == 200, p.big()) {
                room += w.big.bytes_mut(n).capacity() as u64;
            }
        }
    }
    println!(
        "long rows: {N} rows set to 200 bytes, then back to 30: {} buffers made, {} held, {} spare, \
         keeping {room} bytes of room for no row",
        w.big.made(),
        w.big.held(),
        w.big.spare()
    );
}

/// `count <side> <writers> <steps> [rows] [names]`: one side of PK1's frame
/// alone, or its client alone, for cachegrind, the rowless sides among them
/// (`step/count.rs`); at `rows` rows, PK2's 10,000 among them, when given;
/// with `names`, each write under one of that many locks. None when the
/// bench runs as a whole.
fn count_mode() -> Option<ExitCode> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) != Some("count") {
        return None;
    }
    let usage = "usage: kernel-vs-best count \
                 <kernel|kernel-client|best|best-client|follower|follower-leader|rowless|rowless-follower|rowless-follower-leader> \
                 <writers> <steps> [rows] [names]";
    let (Some(side), Some(w), Some(s)) = (args.get(1), args.get(2), args.get(3)) else {
        println!("{usage}");
        return Some(ExitCode::FAILURE);
    };
    let rows = args.get(4).map_or(Ok(ROWS), |r| r.parse::<u32>());
    let names = args.get(5).map_or(Ok(0), |n| n.parse::<u32>());
    let (Ok(writers), Ok(steps), Ok(rows), Ok(names)) = (w.parse::<u64>(), s.parse::<usize>(), rows, names) else {
        println!("{usage}");
        return Some(ExitCode::FAILURE);
    };
    let (asks, _) = build_asks_over(rows);
    step::count(&asks, side, writers, steps, rows, names);
    Some(ExitCode::SUCCESS)
}

fn verdict(line: &str, ok: bool) -> bool {
    println!("{} {line}", if ok { "ok" } else { "FAIL" });
    ok
}

fn median(mut v: Vec<i64>) -> i64 {
    v.sort_unstable();
    v[v.len() / 2]
}

fn nanos(d: Duration) -> u64 {
    u64::try_from(d.as_nanos()).unwrap_or(u64::MAX)
}

fn ps_a_record(ns: u64) -> i64 {
    i64_of(ns * 1000 / RECORDS)
}

/// `a` over `b`, in thousandths.
fn thousandths(a: u64, b: u64) -> i64 {
    i64_of(a * 1000 / b.max(1))
}

fn i64_of(n: u64) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

fn u32_of(n: usize) -> u32 {
    u32::try_from(n).expect("the asks fit in 4 GiB")
}

/// Picoseconds as nanoseconds, one decimal.
fn ns_of(ps: i64) -> String {
    let sign = if ps < 0 { "-" } else { "" };
    let ps = ps.unsigned_abs();
    format!("{sign}{}.{} ns", ps / 1000, ps % 1000 / 100)
}

/// Thousandths as a ratio, three decimals.
fn times_of(t: i64) -> String {
    format!("{}.{:03}", t / 1000, t % 1000)
}

fn cores() -> usize {
    std::thread::available_parallelism().map_or(0, usize::from)
}

fn load() -> String {
    fs::read_to_string("/proc/loadavg")
        .map_or_else(|_| "unknown".into(), |s| s.split(' ').take(3).collect::<Vec<_>>().join(" "))
}

fn thp_mode() -> String {
    fs::read_to_string("/sys/kernel/mm/transparent_hugepage/enabled")
        .map_or_else(|_| "unknown".into(), |s| s.trim().into())
}

fn anon_huge() -> String {
    fs::read_to_string("/proc/self/smaps_rollup")
        .ok()
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with("AnonHugePages:"))
                .map(|l| l.split_whitespace().skip(1).collect::<Vec<_>>().join(" "))
        })
        .map_or_else(|| "unknown".into(), |s| format!("AnonHugePages {s}"))
}
