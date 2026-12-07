//! PK1's frame since step B9a: the kernel's whole leader step against
//! best's whole step, like for like, at a million rows, at 1, 8 and 64
//! writers (crates/kernel/DESIGN.md 5.6).
//!
//! The kernel's step goes through its one door, each part timed alone:
//!
//! - **ask read**: each ask's bytes read by `wire` (SHAPES 7.5), as the
//!   shell will read them, and the caller's count of its writer's numbers;
//! - **judge**: `Input::Asks`, the judge with its warming;
//! - **seal**: `Input::Seal`, the batch's head and its CRC;
//! - **appended** and **committed**: `Input::Appended`, `Input::Committed`,
//!   which let the step's answers go;
//! - **apply**: `Input::Apply` of the batch just sealed, from the tail rows,
//!   with its notices and saved copies;
//! - **take**: `Input::Take`, which hands the step's notices on, with no
//!   listener, so with no bytes.
//!
//! Best's step goes through its matching public pieces, as its own
//! `engine::Kernel::step` calls them, each part timed alone:
//!
//! - **ask read**: `judge::parse` over the step's bytes;
//! - **judge**: `Rows::find_all` (its warming and finds), then for each ask
//!   `Rows::logend`, `Judge::decide`, `Rows::set_logend` and
//!   `Judge::encode_in_place`, which writes its record into the open batch;
//! - **close**: `Batcher::close`, the batch's head (its checksum left 0);
//! - **apply**: `Rows::apply_ops` between `begin_batch` and `end_batch`,
//!   with its notices on, lean, as its stacked form has them (`O_LEAN`):
//!   a notice of flags, key and version, and a row's old bytes kept at its
//!   first change in a window;
//! - **take**: `Rows::take`, which hands the notices on into a buffer the
//!   caller owns and opens a new window, and the spent batch back to the
//!   batcher's pool.
//!
//! Each side has a client outside the clock. Before a step's clock starts
//! it makes the step's asks, each a whole-row set carrying as a version
//! guard the version the client last heard for that row; after the step it
//! hears the answers, as best's own feeder does. So both sides judge a
//! guard, and a second ask of one row in one step is refused on both alike,
//! a few in 10,000. The keys and the draw are the pins' (`build_asks`); the
//! rows hold `tags` as a text on both sides. That began because the judge
//! refused an array until step B11; it takes one since, but the text stays,
//! so every kept reading of PK1 and PK2, and the owner's round of cuts
//! that reads them, is on one frame (the kernel's design, B11's row).
//!
//! The asks come from 1, 8 or 64 writers, one stream each, over a group of
//! 4,096 slots, so the stream table holds a writer's entry in every slot it
//! writes. Best has no streams, so one best form runs beside the three
//! kernel forms. Each form keeps its own store, and the four run in turn,
//! round after round, the first moving on by one. Both sides take each
//! step, so nothing grows from round to round.
//!
//! Outside the step's clock the CRC is timed again alone over each sealed
//! batch, to say what of the seal it is; that time is not in the step's.
//!
//! **The clock check.** Each round is timed whole too, and so is each
//! side's client, its asks made and its answers heard. What is left of the
//! round once the step's parts, the client and the CRC timed alone are
//! taken out is the bench's own glue: the caller hearing its answers
//! between the commit and the apply, the step's checks, the loop and the
//! clock reads. It must stay under [`REST_BAR`] a record and at or above 0,
//! and the CRC timed alone must stay under the seal's time and that bar,
//! both after the untimed round, before any round is timed, and as the
//! median of the timed rounds. So a part of the step run outside its clock,
//! inside the round, shows: its time lands in the glue, or in the CRC timed
//! alone. And a part counted twice shows too: the parts are clocked over
//! stretches of the round that do not overlap, off one clock that never goes
//! back, in whole nanoseconds, so their sum passes the round's time, and the
//! glue goes below 0, only if a stretch is counted twice. A part run inside
//! the client's own work, one that costs less than the bar, or one counted
//! twice that costs less than the glue beside it, does not show (the bench's
//! README).
//!
//! `count` runs one side for a set number of steps after a whole untimed
//! round, for cachegrind's counts a record (the bench's README).

use std::hint::black_box;
use std::time::Instant;

use best::judge::{self, Judge, Verdicts, ASK_WRITE, GUARD_VERSION, NO_ROW, REFUSED};
use best::kernel::{Batcher, Op};
use best::rows::Rows;
use best::store2::Store2;
use best::value::{put_text, put_varint};
use kernel::{Ask, Chunks, Effects, Entry, Group, GroupOpts, Input, Reply};
use wire::ask::{put_ask_write, AskParts, Guard};
use wire::change::{put_steps, Step, Type};
use wire::{Keys, Reader, Version};

use super::{median, nanos, ns_of, thousandths, times_of, verdict, Asks, PK1_BAR, RECORDS, ROWS, STEP, STEPS};

/// The writers PK1 is read at.
const WRITERS: [u64; 3] = [1, 8, 64];
/// The group's slots: so many that a writer's stream entries do not all
/// stay in the cache.
const SLOTS: u32 = 4_096;
/// Timed rounds, after one untimed. Odd, so the median is one round's.
const ROUNDS: usize = 21;
/// The parts of the kernel's step, in order.
const PARTS: [&str; 7] = ["ask read", "judge", "seal", "appended", "committed", "apply", "take"];
/// The parts of best's step, in order.
const BEST_PARTS: [&str; 5] = ["ask read", "judge", "close", "apply", "take"];
/// Room for a step's notices as best's take writes them.
const NOTICE_ROOM: usize = 1 << 16;
/// The most a round's glue may take, in picoseconds a record: what is left
/// of the round's time once the step's parts, the client and the CRC timed
/// alone are taken out (the clock check above). The six kept runs of B9a's
/// review read the kernel's glue at 5.3 to 10.7 ns a record after the
/// untimed round and 5.8 to 7.4 as the median of the rounds, and best's at
/// 0.9 to 2.1 and 1.0 to 1.2, so 15 ns leaves about 4 ns of room for the
/// box's noise after the untimed round, and is still under every part that
/// costs more than the kernel's commit, at 15 ns, whose time would still
/// show over its glue. The least is 0, with no room (the clock check above).
const REST_BAR: i64 = 15_000;
/// Where the kernel's round keeps the CRC timed alone, the client's time
/// and the round's whole time, after the step's seven parts.
const K_CRC: usize = 7;
const K_CLIENT: usize = 8;
const K_WHOLE: usize = 9;
/// Where best's round keeps the client's time and the round's whole time,
/// after the step's five parts.
const B_CLIENT: usize = 5;
const B_WHOLE: usize = 6;

/// A row as best's `put_row(n)` writes it, but `tags` a text: the same
/// bytes on both sides, a value both read.
fn put_row(out: &mut Vec<u8>, n: u32) {
    out.extend_from_slice(&[8, 3, 4, b'n', b'a', b'm', b'e', 7, 4, b'u', b's', b'e', b'r', 1, b'n']);
    best::value::put_int(out, n);
    out.extend_from_slice(&[4, b't', b'a', b'g', b's', 7, 2, b'a', b'b']);
}

/// The value record `c` of a round sets: best's feeder's.
fn value_of(c: usize) -> u32 {
    judge::value_of(u64::try_from(c).expect("a record's number"), false)
}

fn ix(n: u32) -> usize {
    usize::try_from(n).expect("a row's number")
}

/// An empty list of asks that keeps the room of `v`, for asks that borrow
/// other bytes: so a step's asks reuse one buffer, step after step.
fn recycle<'b>(mut v: Vec<Ask<'_>>) -> Vec<Ask<'b>> {
    v.clear();
    v.into_iter().map(|_| unreachable!("the list is empty")).collect()
}

/// The kernel's client: the version each row's last answer named, and the
/// step's asks as SHAPES 7.5's bytes. Outside the clock.
struct KernelClient {
    heard: Vec<Version>,
    src: Vec<u8>,
    spans: Vec<(usize, usize)>,
    value: Vec<u8>,
    keys: Keys,
}

impl KernelClient {
    fn new() -> KernelClient {
        KernelClient {
            heard: vec![Version::ZERO; ix(ROWS)],
            src: Vec::with_capacity(STEP * 64),
            spans: Vec::with_capacity(STEP),
            value: Vec::with_capacity(64),
            keys: Keys::new(),
        }
    }

    /// One ask: a whole-row set of `key` to `put_row(n)`, guarded by the
    /// version last heard for the row.
    fn put(&mut self, key: &str, n: u32, guard: Version) {
        self.value.clear();
        put_row(&mut self.value, n);
        let mut r = Reader::new(&self.value);
        assert!(r.value(&mut self.keys).is_ok() && r.is_done(), "a row's value reads strictly");
        let at = self.src.len();
        put_ask_write(
            &mut self.src,
            Type::Update,
            &[Step::Text(key)],
            &[],
            None,
            Some(&self.value),
            Guard::Version(guard),
        );
        self.spans.push((at, self.src.len()));
    }

    /// The asks of records `from` to `from + STEP` of the round.
    fn make(&mut self, a: &Asks, from: usize) {
        self.src.clear();
        self.spans.clear();
        for c in from..from + STEP {
            let (k0, k1) = a.keys[c];
            let key = core::str::from_utf8(&a.src[k0..k1]).expect("a key is text");
            self.put(key, value_of(c), self.heard[ix(a.rows[c])]);
        }
    }

    /// Hears the answers to the asks `make` made last.
    fn hear(&mut self, a: &Asks, from: usize, answers: &[(u32, Option<Version>)]) {
        for &(k, v) in answers {
            if let Some(v) = v {
                self.heard[ix(a.rows[from + ix(k)])] = v;
            }
        }
    }
}

/// One kernel group and its caller: the group's chunks and effects, each
/// writer's last number, the last entry's index, the buffer the seal hands
/// the batch into, and the step's answers as the caller hears them.
struct Leader {
    writers: u64,
    g: Group,
    c: Chunks,
    fx: Effects,
    numbers: Vec<u64>,
    index: u64,
    buffer: Vec<u8>,
    keys: Keys,
    asks: Vec<Ask<'static>>,
    answers: Vec<(u32, Option<Version>)>,
    taken: u64,
}

impl Leader {
    /// A group that leads in term 1, holding `u0` to `u{ROWS-1}`, each set
    /// once by the writers in turn, through the door, and its client, who
    /// has heard each row's version (not timed).
    fn new(writers: u64) -> (Leader, KernelClient) {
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
            asks: Vec::with_capacity(STEP),
            answers: Vec::with_capacity(STEP),
            taken: 0,
        };
        l.g.step(&mut l.c, Input::Gained { term: 1, tail: &[] }, &mut l.fx);
        let mut cl = KernelClient::new();
        let mut t = [0u64; 8];
        for from in (0..ROWS).step_by(STEP) {
            cl.src.clear();
            cl.spans.clear();
            let to = (from + u32::try_from(STEP).expect("a step")).min(ROWS);
            for i in from..to {
                cl.put(&format!("u{i}"), i, Version::ZERO);
            }
            l.step(&cl.src, &cl.spans, 0, &mut t);
            for &(k, v) in &l.answers {
                cl.heard[ix(from + k)] = v.expect("every row is set once");
            }
        }
        l.taken = 0;
        (l, cl)
    }

    /// One step over the asks `spans` names in `src`, the first of them
    /// record `from` of the round: read, judged, sealed, appended,
    /// committed, applied and taken; each part's time added to `t`, and the
    /// CRC's alone to `t[7]`. Every ask is answered at the commit, and the
    /// take hands on one notice for each ask taken, with no bytes.
    fn step(&mut self, src: &[u8], spans: &[(usize, usize)], from: usize, t: &mut [u64; 8]) {
        let t0 = Instant::now();
        let mut asks = recycle(core::mem::take(&mut self.asks));
        for (k, &(a0, a1)) in spans.iter().enumerate() {
            let write = Reader::new(&src[a0..a1]).ask_write(&mut self.keys).expect("an ask reads");
            let w = u64::try_from(from + k).expect("a record's number") % self.writers;
            let n = &mut self.numbers[usize::try_from(w).expect("a writer")];
            *n += 1;
            let parts =
                AskParts { stream: w + 1, number: *n, floor: n.saturating_sub(8), copy: 0, before: 0, count: 1, write };
            let tag = u32::try_from(k).expect("an ask's place in its step");
            asks.push(Ask { reply: Reply { link: 1, tag, ask: *n, session: 3 }, parts });
        }
        let t1 = Instant::now();
        self.g.step(&mut self.c, Input::Asks(&asks), &mut self.fx);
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
        // The caller hears the answers here, outside the clock.
        self.answers.clear();
        for a in &self.fx.answers {
            self.answers.push((a.reply.tag, if a.code == 0 { a.version } else { None }));
        }
        let t6 = Instant::now();
        let e = Entry { index: self.index, term: 1, data: &self.buffer };
        self.g.step(&mut self.c, Input::Apply(e), &mut self.fx);
        let t7 = Instant::now();
        self.g.step(&mut self.c, Input::Take, &mut self.fx);
        let t8 = Instant::now();
        self.asks = recycle(asks);
        let taken = self.answers.iter().filter(|a| a.1.is_some()).count();
        assert!(self.answers.len() == spans.len(), "every ask answered at the commit");
        assert!(self.fx.notices.len() == taken && self.fx.arena.is_empty(), "a notice an ask taken, with no bytes");
        self.taken += u64::try_from(taken).expect("a count");
        // The CRC alone over the batch just sealed, outside the step's
        // clock: what of the seal it is.
        let body = self.buffer.len() - 4;
        let c0 = Instant::now();
        let crc = wire::crc::crc32(black_box(&self.buffer[..body]));
        let c1 = Instant::now();
        assert!(self.buffer[body..] == crc.to_le_bytes(), "the seal wrote the batch's CRC");
        let parts = [(t0, t1), (t1, t2), (t2, t3), (t3, t4), (t4, t5), (t6, t7), (t7, t8), (c0, c1)];
        for (k, (a, b)) in parts.into_iter().enumerate() {
            t[k] += nanos(b - a);
        }
    }
}

/// `steps` steps of the round's asks through the kernel: each part's time,
/// the CRC's alone, the client's, and the round's whole.
fn kernel_round(l: &mut Leader, cl: &mut KernelClient, a: &Asks, steps: usize) -> [u64; 10] {
    let mut t = [0u64; 10];
    let mut part = [0u64; 8];
    let w0 = Instant::now();
    for k in 0..steps {
        let from = k * STEP;
        let m0 = Instant::now();
        cl.make(a, from);
        let m1 = Instant::now();
        l.step(&cl.src, &cl.spans, from, &mut part);
        let h0 = Instant::now();
        cl.hear(a, from, &l.answers);
        let h1 = Instant::now();
        t[K_CLIENT] += nanos(m1 - m0) + nanos(h1 - h0);
    }
    t[K_WHOLE] = nanos(w0.elapsed());
    t[..8].copy_from_slice(&part);
    t
}

/// Best's client: the version each row's last answer named, and the step's
/// asks in best's own form (its `Feeder::make`'s whole-row set). Outside
/// the clock.
struct BestClient {
    heard: Vec<u64>,
    src: Vec<u8>,
}

impl BestClient {
    /// One ask: tag `k`, call id `call`, a whole-row set of `key` to
    /// `put_row(n)`, guarded by `guard`.
    fn put(&mut self, k: usize, call: usize, key: &[u8], n: u32, guard: u64) {
        self.src.push(ASK_WRITE);
        put_varint(&mut self.src, u64::try_from(k).expect("a tag"));
        put_varint(&mut self.src, u64::try_from(call).expect("a call id"));
        self.src.extend_from_slice(&[0, 1, 1]);
        put_text(&mut self.src, key);
        put_row(&mut self.src, n);
        self.src.push(GUARD_VERSION);
        put_varint(&mut self.src, guard);
    }

    fn make(&mut self, a: &Asks, from: usize) {
        self.src.clear();
        for k in 0..STEP {
            let c = from + k;
            let (k0, k1) = a.keys[c];
            let guard = self.heard[ix(a.rows[c])];
            self.put(k, c + 1, &a.src[k0..k1], value_of(c), guard);
        }
    }

    fn hear(&mut self, a: &Asks, from: usize, answers: &[(u64, u64)]) {
        for &(k, seq) in answers {
            if seq != REFUSED {
                self.heard[ix(a.rows[from + usize::try_from(k).expect("a tag")])] = seq;
            }
        }
    }
}

/// Best's side: its store as `engine::make_store` makes it for the stacked
/// form, its judge, its batcher, and the room its step reuses.
struct BestSide {
    st: Store2,
    judge: Judge,
    batcher: Batcher,
    asks: Vec<judge::Ask>,
    keys: Vec<(usize, usize)>,
    hs: Vec<u32>,
    rows: Vec<u32>,
    v: Verdicts,
    ops: Vec<Op>,
    batches: Vec<Vec<u8>>,
    dst: Vec<u8>,
    clock: u64,
    taken: u64,
}

impl BestSide {
    /// Best's store of `u0` to `u{ROWS-1}` as `make_store` makes it with
    /// `O_SLOTS`, `O_WARM2` and `O_LEAN`, each row then set once through
    /// best's own pieces to `put_row(i)` with `tags` a text, so both sides
    /// hold the same rows; and its client, who has heard each row's version
    /// (not timed).
    fn new() -> (BestSide, BestClient) {
        let mut st = Store2::with_capacity(ix(ROWS));
        st.fill(ROWS);
        st.notify = true;
        st.shadowing = true;
        st.logend_here = true;
        st.warm_mode = 1;
        st.lean = true;
        st.slot_notes = false;
        let mut b = BestSide {
            st,
            judge: Judge::new(ix(ROWS), false, false),
            batcher: Batcher::default(),
            asks: Vec::with_capacity(STEP),
            keys: Vec::with_capacity(STEP),
            hs: Vec::with_capacity(STEP),
            rows: Vec::with_capacity(STEP),
            v: Verdicts::default(),
            ops: Vec::with_capacity(STEP),
            batches: Vec::new(),
            dst: vec![0; NOTICE_ROOM],
            clock: 0,
            taken: 0,
        };
        let mut cl = BestClient { heard: vec![0; ix(ROWS)], src: Vec::with_capacity(STEP * 64) };
        let mut t = [0u64; 5];
        for from in (0..ROWS).step_by(STEP) {
            cl.src.clear();
            let to = (from + u32::try_from(STEP).expect("a step")).min(ROWS);
            for i in from..to {
                cl.put(ix(i - from), ix(i) + 1, format!("u{i}").as_bytes(), i, 0);
            }
            b.step(&cl.src, &mut t);
            for &(k, seq) in &b.v.answers {
                assert!(seq != REFUSED, "every row is set once");
                cl.heard[ix(from) + usize::try_from(k).expect("a tag")] = seq;
            }
        }
        b.taken = 0;
        (b, cl)
    }

    /// One step over the asks in `src`, through best's public pieces as its
    /// own step calls them; each part's time added to `t`. Every ask is
    /// answered, and the take hands on a notice for each ask taken.
    fn step(&mut self, src: &[u8], t: &mut [u64; 5]) {
        let t0 = Instant::now();
        self.asks.clear();
        self.keys.clear();
        self.v.clear();
        self.ops.clear();
        let mut p = 0;
        while p < src.len() {
            let (a, q) = judge::parse(src, p).expect("an ask reads");
            self.asks.push(a);
            p = q;
        }
        let t1 = Instant::now();
        for a in &self.asks {
            self.keys.push(a.key);
        }
        self.st.find_all(src, &self.keys, &mut self.hs, &mut self.rows);
        for (a, &row) in self.asks.iter().zip(&self.rows) {
            let cur = if row == NO_ROW { 0 } else { self.st.logend(row) };
            if let Some((seq, stream)) = self.judge.decide(src, a, row, cur, false, &mut self.v) {
                self.st.set_logend(row, seq);
                self.ops.push(Judge::encode_in_place(src, a, row, seq, stream, self.clock, &mut self.batcher));
            }
        }
        let t2 = Instant::now();
        self.batcher.close(self.clock);
        core::mem::swap(&mut self.batches, &mut self.batcher.done);
        let t3 = Instant::now();
        self.st.begin_batch();
        self.st.apply_ops(&self.batches, &self.ops);
        self.st.end_batch();
        let t4 = Instant::now();
        let noticed = self.st.noticed;
        let t5 = Instant::now();
        let n = self.st.take(&mut self.dst).expect("a step's notices fit");
        self.batcher.pool.append(&mut self.batches);
        let t6 = Instant::now();
        self.clock += 1;
        let taken = u64::from(self.v.records);
        assert!(self.v.answers.len() == self.asks.len(), "every ask answered");
        assert!(noticed == taken && (n > 0) == (taken > 0), "a notice an ask taken, handed on at the take");
        self.taken += taken;
        let parts = [(t0, t1), (t1, t2), (t2, t3), (t3, t4), (t5, t6)];
        for (k, (a, b)) in parts.into_iter().enumerate() {
            t[k] += nanos(b - a);
        }
    }
}

/// `steps` steps of the round's asks through best: each part's time, the
/// client's, and the round's whole.
fn best_round(b: &mut BestSide, cl: &mut BestClient, a: &Asks, steps: usize) -> [u64; 7] {
    let mut t = [0u64; 7];
    let mut part = [0u64; 5];
    let w0 = Instant::now();
    for k in 0..steps {
        let from = k * STEP;
        let m0 = Instant::now();
        cl.make(a, from);
        let m1 = Instant::now();
        b.step(&cl.src, &mut part);
        let h0 = Instant::now();
        cl.hear(a, from, &b.v.answers);
        let h1 = Instant::now();
        t[B_CLIENT] += nanos(m1 - m0) + nanos(h1 - h0);
    }
    t[B_WHOLE] = nanos(w0.elapsed());
    t[..5].copy_from_slice(&part);
    t
}

/// A kernel round's glue, picoseconds a record: the round's whole time less
/// the step's parts, the CRC timed alone and the client's time.
fn kernel_rest(t: &[u64; 10]) -> i64 {
    let named: u64 = t[..K_WHOLE].iter().sum();
    ps(t[K_WHOLE]) - ps(named)
}

/// A best round's glue, picoseconds a record, as [`kernel_rest`].
fn best_rest(t: &[u64; 7]) -> i64 {
    let named: u64 = t[..B_WHOLE].iter().sum();
    ps(t[B_WHOLE]) - ps(named)
}

/// The clock check (the module's head) on each kernel form's glue, CRC
/// timed alone and seal, and best's glue, picoseconds a record: the glue
/// from 0 to [`REST_BAR`], and the CRC timed alone under the seal and that
/// bar. Gives the line to print, and whether it holds.
fn clock_check(kernel: &[(i64, i64, i64)], best: i64) -> (String, bool) {
    let glue = |rest: i64| (0..=REST_BAR).contains(&rest);
    let mut ok = glue(best);
    let mut line = Vec::new();
    for (w, &(rest, crc, seal)) in WRITERS.iter().zip(kernel) {
        ok &= glue(rest) && crc <= seal + REST_BAR;
        line.push(format!("kernel {w} glue {}, CRC alone {} (seal {})", ns_of(rest), ns_of(crc), ns_of(seal)));
    }
    line.push(format!("best glue {}", ns_of(best)));
    (line.join("; "), ok)
}

/// One kernel round's glue, CRC timed alone and seal, for [`clock_check`].
fn kernel_clock(t: &[u64; 10]) -> (i64, i64, i64) {
    (kernel_rest(t), ps(t[K_CRC]), ps(t[2]))
}

/// After the untimed round: every row's value the same in each kernel group
/// and in best's store, and each form took the same asks.
fn check_agree(leaders: &[(Leader, KernelClient)], b: &BestSide) {
    let (mut rows, mut out) = (Vec::new(), Vec::new());
    for i in 0..ROWS {
        let key = format!("u{i}");
        rows.clear();
        put_steps(&mut rows, &[Step::Text(&key)]);
        let theirs = b.st.read(key.as_bytes()).expect("best holds the row");
        for (l, _) in leaders {
            let (_, ours) = l.g.read(&l.c, &rows, &mut out).expect("the kernel holds the row");
            assert!(ours == theirs, "{key}: the kernel with {} writers and best differ", l.writers);
        }
    }
    for (l, _) in leaders {
        assert!(l.taken == b.taken, "the kernel with {} writers took {}, best {}", l.writers, l.taken, b.taken);
    }
    assert!(b.taken * 1000 >= RECORDS * 999 && b.taken < RECORDS, "a few in 10,000 refused, {} taken", b.taken);
}

/// Nanoseconds over a round's records, as picoseconds a record.
fn ps(ns: u64) -> i64 {
    i64::try_from(ns * 1000 / RECORDS).unwrap_or(i64::MAX)
}

/// PK1: the kernel's whole step at each writer count over best's, in turn,
/// round by round. Gives whether each count is under the bar.
pub(crate) fn frame(a: &Asks) -> bool {
    let made = Instant::now();
    let mut leaders: Vec<(Leader, KernelClient)> = WRITERS.iter().map(|&w| Leader::new(w)).collect();
    let (mut best, mut bc) = BestSide::new();
    println!(
        "PK1 frame: made {} groups of {ROWS} rows through the door and best's store through its pieces in {} ms (not \
         timed)",
        WRITERS.len(),
        made.elapsed().as_millis()
    );
    // One untimed round of each, then the check, then the timed rounds in
    // turn.
    let first: Vec<[u64; 10]> = leaders.iter_mut().map(|(l, cl)| kernel_round(l, cl, a, STEPS)).collect();
    let first_best = best_round(&mut best, &mut bc, a, STEPS);
    check_agree(&leaders, &best);
    let (line, held) = clock_check(&first.iter().map(kernel_clock).collect::<Vec<_>>(), best_rest(&first_best));
    assert!(
        held,
        "the clock check: some of the step runs outside its clock, or is counted twice ({line}; glue from 0 to {} \
         a record)",
        ns_of(REST_BAR)
    );
    println!("clock check: after the untimed round, a record: {line} (glue from 0 to {})", ns_of(REST_BAR));
    println!(
        "step check: after a round of each form, all {ROWS} rows agree in value, kernel and best, and each form took \
         {} of {RECORDS} asks, the rest refused by their version guard",
        best.taken
    );
    let forms = WRITERS.len() + 1;
    let mut kt: Vec<Vec<[u64; 10]>> = vec![Vec::new(); WRITERS.len()];
    let mut bt: Vec<[u64; 7]> = Vec::new();
    for r in 0..ROUNDS {
        let mut line = Vec::new();
        for k in 0..forms {
            let at = (r + k) % forms;
            if at < WRITERS.len() {
                let (l, cl) = &mut leaders[at];
                kt[at].push(kernel_round(l, cl, a, STEPS));
            } else {
                bt.push(best_round(&mut best, &mut bc, a, STEPS));
            }
        }
        for (w, t) in WRITERS.iter().zip(&kt) {
            line.push(format!("kernel {w} {}", ns_of(ps(t[r][..7].iter().sum()))));
        }
        line.push(format!("best {}", ns_of(ps(bt[r][..5].iter().sum()))));
        println!("step round {r:2}: {}", line.join(", "));
    }
    let best_whole = median(bt.iter().map(|b| ps(b[..5].iter().sum())).collect());
    let best_parts: Vec<String> = (0..BEST_PARTS.len())
        .map(|p| format!("{} {}", BEST_PARTS[p], ns_of(median(bt.iter().map(|b| ps(b[p])).collect()))))
        .collect();
    println!("best's whole step: median {} a record; {}", ns_of(best_whole), best_parts.join(", "));
    let mut ok = true;
    for (w, t) in WRITERS.iter().zip(&kt) {
        let whole = median(t.iter().map(|p| ps(p[..7].iter().sum())).collect());
        let parts: Vec<String> = (0..PARTS.len())
            .map(|p| format!("{} {}", PARTS[p], ns_of(median(t.iter().map(|x| ps(x[p])).collect()))))
            .collect();
        let crc = median(t.iter().map(|x| ps(x[K_CRC])).collect());
        println!(
            "kernel's whole step, {w:2} writer{}: median {} a record; {}; of the seal, the CRC alone {} (timed again \
             outside the step's clock)",
            if *w == 1 { " " } else { "s" },
            ns_of(whole),
            parts.join(", "),
            ns_of(crc)
        );
    }
    let kernel: Vec<(i64, i64, i64)> = kt
        .iter()
        .map(|t| {
            let m = |f: fn(&(i64, i64, i64)) -> i64| median(t.iter().map(kernel_clock).map(|c| f(&c)).collect());
            (m(|c| c.0), m(|c| c.1), m(|c| c.2))
        })
        .collect();
    let (line, held) = clock_check(&kernel, median(bt.iter().map(best_rest).collect()));
    ok &= verdict(
        &format!("clock check, the median of the rounds, a record: {line} (glue from 0 to {})", ns_of(REST_BAR)),
        held,
    );
    for (w, t) in WRITERS.iter().zip(&kt) {
        let ratios: Vec<i64> =
            t.iter().zip(&bt).map(|(p, b)| thousandths(p[..7].iter().sum(), b[..5].iter().sum())).collect();
        let (low, high) = (ratios.iter().min().copied().unwrap_or(0), ratios.iter().max().copied().unwrap_or(0));
        let pk1 = median(ratios);
        ok &= verdict(
            &format!(
                "PK1 at {w:2} writer{}: the kernel's whole step over best's, median {} times (rounds {} to {}; bar {})",
                if *w == 1 { " " } else { "s" },
                times_of(pk1),
                times_of(low),
                times_of(high),
                times_of(PK1_BAR)
            ),
            pk1 <= PK1_BAR,
        );
    }
    ok
}

/// One side alone for cachegrind: its store made and one untimed round
/// run, then `steps` steps more. Two runs that differ only in `steps` give
/// the counts of the steps between them. The client makes and hears each
/// step's asks there too, so `kernel-client` and `best-client` run the
/// same round, then only the client's part of `steps` steps more: its asks
/// made, and the last step's answers heard again. A side's count less its
/// client's is the step's alone.
pub(crate) fn count(a: &Asks, side: &str, writers: u64, steps: usize) {
    assert!(steps <= STEPS, "at most {STEPS} steps");
    match side {
        "kernel" | "kernel-client" => {
            let (mut l, mut cl) = Leader::new(writers);
            kernel_round(&mut l, &mut cl, a, STEPS);
            if side == "kernel" {
                kernel_round(&mut l, &mut cl, a, steps);
            } else {
                let last = (STEPS - 1) * STEP;
                for k in 0..steps {
                    cl.make(a, k * STEP);
                    cl.hear(a, last, black_box(&l.answers));
                }
            }
            println!("count: {side} with {writers} writers, {steps} steps after a round, {} asks taken", l.taken);
        }
        "best" | "best-client" => {
            let (mut b, mut cl) = BestSide::new();
            best_round(&mut b, &mut cl, a, STEPS);
            if side == "best" {
                best_round(&mut b, &mut cl, a, steps);
            } else {
                let last = (STEPS - 1) * STEP;
                for k in 0..steps {
                    cl.make(a, k * STEP);
                    cl.hear(a, last, black_box(&b.v.answers));
                }
            }
            println!("count: {side}, {steps} steps after a round, {} asks taken", b.taken);
        }
        _ => panic!("count: the side is kernel, kernel-client, best or best-client, not {side}"),
    }
}
