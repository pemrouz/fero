//! A reading of the kernel's whole leader step, and of best's, at a
//! million rows: not a pin (crates/kernel/DESIGN.md 5.6 and 7.2).
//!
//! PK1's frame is still step B3's find and set (DESIGN 5.6). This reading
//! times what steps B5, B6 and B8 built, through the kernel's one door, so
//! a timed number covers the whole step before it joins PK1's frame. Each
//! step of 256 whole-row sets on known keys goes:
//!
//! - **ask read**: each ask's bytes read by `wire` (SHAPES 7.5), as the
//!   shell will read them, and the caller's count of its writer's numbers;
//! - **judge**: `Input::Asks`, the judge with its warming;
//! - **seal**: `Input::Seal`, the batch's head and its CRC;
//! - **appended** and **committed**: `Input::Appended`, `Input::Committed`,
//!   which let the step's answers go;
//! - **apply**: `Input::Apply` of the batch just sealed, from the tail rows;
//! - **take**: `Input::Take`, which hands the step's notices on, with no
//!   listener, so with no bytes (since step B8).
//!
//! The asks come from 1, 8 or 64 writers, one stream each, over a group of
//! 4,096 slots, so the stream table holds a writer's entry in every slot it
//! writes: the judge's probe of it is the cost that grows with writers
//! (DESIGN 5.6's table). The keys and the draw are the pins' (`build_asks`);
//! the rows hold `tags` as a text, since the judge refuses an array until
//! step B11, so they are a byte or so shorter than best's.
//!
//! Best's whole step is its own kernel thread's, `engine::Kernel::step`,
//! with its stacked ways but the link thread and huge pages (`O_INPLACE`,
//! `O_SLOTS`, `O_WARM2`, `O_LEAN`): its feeder makes the asks inside the
//! step, so that part (best's `C_MAKE`) is taken out; its asks carry a
//! version guard, the kernel's none. Its parts are its own counters: judge
//! (parse, find, decide, write in place), close, apply, answer.
//!
//! Since step B8 the kernel takes each step, so its window of notices
//! empties each step and its two buffers go back and forth. Best's list of
//! notices still grows by one a record through the rounds, inside the
//! clock, as its own runs had it; that is why this reading runs fewer
//! rounds than the pins.
//! Each form keeps its own store, and the four run in turn, round after
//! round, the first moving on by one.

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Instant;

use best::engine::{self, Shared, C_ANSWER, C_COMMIT, C_JUDGE, C_MAKE, C_OUT, O_INPLACE, O_LEAN, O_SLOTS, O_WARM2};
use kernel::{Ask, Chunks, Effects, Entry, Group, GroupOpts, Input, Reply};
use wire::ask::{put_ask_write, AskParts, Guard};
use wire::change::{Step, Type};
use wire::{Keys, Reader};

use super::{median, nanos, ns_of, thousandths, times_of, Asks, RECORDS, ROWS, STEP, STEPS};

/// The writers the reading runs with.
const WRITERS: [u64; 3] = [1, 8, 64];
/// The group's slots: so many that a writer's stream entries do not all
/// stay in the cache.
const SLOTS: u32 = 4_096;
/// Timed rounds, after one untimed. Odd, so the median is one round's.
const ROUNDS: usize = 5;
/// The parts of the kernel's step, in order.
const PARTS: [&str; 7] = ["ask read", "judge", "seal", "appended", "committed", "apply", "take"];
/// Best's parts, from its counters.
const BEST_PARTS: [&str; 4] = ["judge", "close", "apply", "answer"];

/// Every ask of a round as SHAPES 7.5's bytes, built before any clock
/// starts.
struct Bytes {
    src: Vec<u8>,
    spans: Vec<(usize, usize)>,
}

/// One kernel group and its caller: the group's chunks and effects, each
/// writer's last number, the next entry's index, and the buffer the seal
/// takes, handed back once its batch is applied.
struct Leader {
    writers: u64,
    g: Group,
    c: Chunks,
    fx: Effects,
    numbers: Vec<u64>,
    index: u64,
    buffer: Vec<u8>,
    keys: Keys,
}

/// A row as best's `put_row(n)` writes it, but `tags` a text.
fn put_row(out: &mut Vec<u8>, n: u32) {
    out.extend_from_slice(&[8, 3, 4, b'n', b'a', b'm', b'e', 7, 4, b'u', b's', b'e', b'r', 1, b'n']);
    best::value::put_int(out, n);
    out.extend_from_slice(&[4, b't', b'a', b'g', b's', 7, 2, b'a', b'b']);
}

/// A whole-row set of `key` to `put_row(n)`, as an ask's write.
fn put_ask(out: &mut Vec<u8>, key: &[u8], n: u32, value: &mut Vec<u8>, keys: &mut Keys) {
    value.clear();
    put_row(value, n);
    let mut r = Reader::new(value);
    assert!(r.value(keys).is_ok() && r.is_done(), "a row's value reads strictly");
    let key = core::str::from_utf8(key).expect("a key is text");
    put_ask_write(out, Type::Update, &[Step::Text(key)], &[], None, Some(value), Guard::None);
}

/// The pins' asks as ask bytes, each value best's for that record.
fn ask_bytes(a: &Asks) -> Bytes {
    let mut b = Bytes { src: Vec::with_capacity(a.keys.len() * 48), spans: Vec::with_capacity(a.keys.len()) };
    let (mut value, mut keys) = (Vec::new(), Keys::new());
    for (c, &(k0, k1)) in a.keys.iter().enumerate() {
        let at = b.src.len();
        let n = best::judge::value_of(u64::try_from(c).expect("a record's number"), false);
        put_ask(&mut b.src, &a.src[k0..k1], n, &mut value, &mut keys);
        b.spans.push((at, b.src.len()));
    }
    b
}

impl Leader {
    /// A group that leads in term 1, holding `u0` to `u{ROWS-1}`, each set
    /// once by the writers in turn, through the door (not timed).
    fn new(writers: u64) -> Leader {
        let opts = GroupOpts { resource: [0; 16], group: 0, slots: SLOTS };
        let mut l = Leader {
            writers,
            g: Group::new(&opts),
            c: Chunks::new(),
            fx: Effects::new(),
            numbers: vec![0; usize::try_from(writers).expect("a few writers")],
            index: 0,
            buffer: Vec::new(),
            keys: Keys::new(),
        };
        l.g.step(&mut l.c, Input::Gained { term: 1, tail: &[] }, &mut l.fx);
        let (mut fill, mut value, mut keys) = (Bytes { src: Vec::new(), spans: Vec::new() }, Vec::new(), Keys::new());
        for from in (0..ROWS).step_by(STEP) {
            fill.src.clear();
            fill.spans.clear();
            for i in from..(from + u32::try_from(STEP).expect("a step")).min(ROWS) {
                let at = fill.src.len();
                put_ask(&mut fill.src, format!("u{i}").as_bytes(), i, &mut value, &mut keys);
                fill.spans.push((at, fill.src.len()));
            }
            let (mut asks, mut t) = (Vec::with_capacity(STEP), [0u64; 7]);
            l.step(&fill, 0, fill.spans.len(), &mut asks, &mut t);
        }
        l
    }

    /// One step: the asks `from` to `to` of `b` read into `asks`, judged,
    /// sealed, appended, committed, applied and taken; each part's time
    /// added to `t`. Every ask must be taken, every answer let go at the
    /// commit, and the take must hand on a notice a record.
    fn step<'b>(&mut self, b: &'b Bytes, from: usize, to: usize, asks: &mut Vec<Ask<'b>>, t: &mut [u64; 7]) {
        let t0 = Instant::now();
        asks.clear();
        for (k, &(a0, a1)) in b.spans[from..to].iter().enumerate() {
            let write = Reader::new(&b.src[a0..a1]).ask_write(&mut self.keys).expect("an ask reads");
            let w = u64::try_from(from + k).expect("a record's number") % self.writers;
            let n = &mut self.numbers[usize::try_from(w).expect("a writer")];
            *n += 1;
            let parts =
                AskParts { stream: w + 1, number: *n, floor: n.saturating_sub(8), copy: 0, before: 0, count: 1, write };
            asks.push(Ask { reply: Reply { link: 1, tag: 2, ask: *n, session: 3 }, parts });
        }
        let t1 = Instant::now();
        self.g.step(&mut self.c, Input::Asks(asks), &mut self.fx);
        let t2 = Instant::now();
        core::mem::swap(&mut self.fx.batch, &mut self.buffer);
        self.g.step(&mut self.c, Input::Seal { clock: self.index }, &mut self.fx);
        core::mem::swap(&mut self.fx.batch, &mut self.buffer);
        let t3 = Instant::now();
        self.index += 1;
        self.g.step(&mut self.c, Input::Appended { index: self.index, term: 1 }, &mut self.fx);
        let t4 = Instant::now();
        self.g.step(&mut self.c, Input::Committed { index: self.index }, &mut self.fx);
        let t5 = Instant::now();
        let answers = self.fx.answers.len();
        let taken = self.fx.answers.iter().all(|a| a.code == 0);
        let e = Entry { index: self.index, term: 1, data: &self.buffer };
        self.g.step(&mut self.c, Input::Apply(e), &mut self.fx);
        let t6 = Instant::now();
        self.g.step(&mut self.c, Input::Take, &mut self.fx);
        let t7 = Instant::now();
        assert!(answers == to - from && taken, "every ask taken, and its answer let go at the commit");
        assert!(self.fx.notices.len() == to - from && self.fx.arena.is_empty(), "a notice a record, with no bytes");
        let parts = [(t0, t1), (t1, t2), (t2, t3), (t3, t4), (t4, t5), (t5, t6), (t6, t7)];
        for (k, (a, b)) in parts.into_iter().enumerate() {
            t[k] += nanos(b - a);
        }
    }

    /// One round of every ask: each part's time.
    fn round(&mut self, b: &Bytes) -> [u64; 7] {
        let (mut asks, mut t) = (Vec::with_capacity(STEP), [0u64; 7]);
        for k in 0..STEPS {
            self.step(b, k * STEP, (k + 1) * STEP, &mut asks, &mut t);
        }
        t
    }
}

/// Best's kernel thread over its own store of `ROWS` rows.
struct Best {
    sh: Arc<Shared>,
    k: engine::Kernel,
    /// The asks it took in the timed rounds.
    taken: u64,
}

impl Best {
    fn new() -> Best {
        let opts = O_INPLACE | O_SLOTS | O_WARM2 | O_LEAN;
        let store = engine::make_store(ROWS, opts, &|_: &[(usize, usize)]| {});
        let sh = Arc::new(Shared::new(opts, store));
        let k = engine::Kernel::new(&sh, ROWS, 0, 0, opts);
        Best { sh, k, taken: 0 }
    }

    /// One round of 512,000 asks its feeder makes: its time less the
    /// feeder's, and its parts.
    fn round(&mut self) -> (u64, [u64; 4]) {
        let counter = |i: usize| self.sh.c[i].load(Ordering::Relaxed);
        let before = [C_MAKE, C_JUDGE, C_COMMIT, C_OUT, C_ANSWER].map(counter);
        let at = Instant::now();
        let mut records = 0u64;
        for _ in 0..STEPS {
            records += u64::from(self.k.step(&self.sh, u32::try_from(STEP).expect("a step")));
        }
        let all = nanos(at.elapsed());
        let counter = |i: usize| self.sh.c[i].load(Ordering::Relaxed);
        let after = [C_MAKE, C_JUDGE, C_COMMIT, C_OUT, C_ANSWER].map(counter);
        // Best's feeder guards each ask with the row's version, so the
        // second ask of a row in one step is refused, as in best's own runs.
        assert!(records * 100 >= RECORDS * 99, "best took {records} of {RECORDS} asks");
        self.taken += records;
        let d: Vec<u64> = after.iter().zip(before).map(|(a, b)| a - b).collect();
        (all - d[0], [d[1], d[2], d[3], d[4]])
    }
}

/// Nanoseconds over a round's records, as picoseconds a record.
fn ps(ns: u64) -> i64 {
    i64::try_from(ns * 1000 / RECORDS).unwrap_or(i64::MAX)
}

/// The reading: the kernel's step at each writer count and best's, in
/// turn, each part's median a record, and the whole step's over best's.
pub(crate) fn reading(a: &Asks) {
    let made = Instant::now();
    let bytes = ask_bytes(a);
    let mut leaders: Vec<Leader> = WRITERS.iter().map(|&w| Leader::new(w)).collect();
    let mut best = Best::new();
    println!(
        "step reading: made {} groups of {ROWS} rows through the door and best's store in {} ms (not timed)",
        WRITERS.len(),
        made.elapsed().as_millis()
    );
    // One untimed round of each, then the timed ones in turn.
    for l in &mut leaders {
        l.round(&bytes);
    }
    best.round();
    best.taken = 0;
    let forms = WRITERS.len() + 1;
    let mut kt: Vec<Vec<[u64; 7]>> = vec![Vec::new(); WRITERS.len()];
    let mut bt: Vec<(u64, [u64; 4])> = Vec::new();
    for r in 0..ROUNDS {
        for k in 0..forms {
            let at = (r + k) % forms;
            if at < WRITERS.len() {
                kt[at].push(leaders[at].round(&bytes));
            } else {
                bt.push(best.round());
            }
        }
    }
    let best_whole = median(bt.iter().map(|b| ps(b.0)).collect());
    let best_parts: Vec<String> = (0..4)
        .map(|p| format!("{} {}", BEST_PARTS[p], ns_of(median(bt.iter().map(|b| ps(b.1[p])).collect()))))
        .collect();
    println!(
        "step reading, best's whole step (its feeder's part taken out): {} a record; {}; it took {} of {} asks, the \
         rest refused by their version guard",
        ns_of(best_whole),
        best_parts.join(", "),
        best.taken,
        RECORDS * u64::try_from(ROUNDS).expect("a few rounds")
    );
    for (w, t) in WRITERS.iter().zip(&kt) {
        let whole = median(t.iter().map(|p| ps(p.iter().sum())).collect());
        let ratio = median(t.iter().zip(&bt).map(|(p, b)| thousandths(p.iter().sum(), b.0)).collect());
        let parts: Vec<String> =
            (0..7).map(|p| format!("{} {}", PARTS[p], ns_of(median(t.iter().map(|x| ps(x[p])).collect())))).collect();
        println!(
            "step reading, {w:2} writer{}: {} a record, {} times best's whole step (no bar: a reading, DESIGN 7.2); {}",
            if *w == 1 { " " } else { "s" },
            ns_of(whole),
            times_of(ratio),
            parts.join(", ")
        );
    }
}
