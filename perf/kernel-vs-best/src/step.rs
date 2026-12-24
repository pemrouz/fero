//! PK1's frame: the kernel's whole leader step against best's whole step,
//! like for like, at a million rows, at 1, 8 and 64 writers
//! (crates/kernel/DESIGN.md 5.6); and the frames of PK2 to PK6 beside it.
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
//! rows hold `tags` as a text on both sides. The text stays, though the
//! judge takes an array, so every kept reading of PK1 and PK2 is on one
//! frame.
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
//! The same frame, [`whole`], runs PK2 at 10,000 rows and PK3 with field
//! writes on rows of two fields. Beside it, [`follower_frame`] times PK4, a
//! follower's apply from bytes against best's, and [`lag_frame`] PK6, the
//! apply four batches late against the apply at once (DESIGN 5.6).
//!
//! `count` runs one side for a set number of steps after a whole untimed
//! round, for cachegrind's counts a record (the bench's README).

use std::hint::black_box;
use std::time::Instant;

use best::judge::{self, Judge, Verdicts, ASK_WRITE, GUARD_VERSION, NO_ROW, REFUSED};
use best::kernel::{Batcher, Op};
use best::rows::Rows;
use best::store::{Span, Store};
use best::store2::Store2;
use best::value::{put_text, put_varint};
use kernel::{Ask, Chunks, Effects, Entry, Group, GroupOpts, Input, Reply};
use wire::ask::{put_ask_write, AskParts, Guard, Item};
use wire::change::{put_steps, Step, Type};
use wire::{Keys, Reader, Version};

use super::{median, nanos, ns_of, thousandths, times_of, verdict, Asks, PK1_BAR, RECORDS, ROWS, STEP, STEPS};

/// The writers PK1 is read at.
pub(crate) const WRITERS: [u64; 3] = [1, 8, 64];
/// The group's slots: so many that a writer's stream entries do not all
/// stay in the cache.
const SLOTS: u32 = 4_096;
/// PK6's lag: the batches sealed and appended before one commit.
const LAG: usize = 4;
/// PK2's rows.
pub(crate) const ROWS_PK2: u32 = 10_000;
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

/// PK3's row of two fields, `{ name: 'user', n }`.
fn put_row2(out: &mut Vec<u8>, n: u32) {
    out.extend_from_slice(&[8, 2, 4, b'n', b'a', b'm', b'e', 7, 4, b'u', b's', b'e', b'r', 1, b'n']);
    best::value::put_int(out, n);
}

/// What a frame's rows hold and what its asks write: PK1's whole-row sets
/// of `put_row`, or PK3's field writes of `n` on rows of `put_row2`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Shape {
    Whole,
    Field,
}

impl Shape {
    /// Row `n` as the frame's rows hold it.
    fn row(self, out: &mut Vec<u8>, n: u32) {
        match self {
            Shape::Whole => put_row(out, n),
            Shape::Field => put_row2(out, n),
        }
    }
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
/// step's asks as SHAPES 7.5's bytes. Outside the clock. With `locks`,
/// `count`'s lock side: a round's asks each under row `r`'s lock `l{r %
/// names}` at the token (1, 1) in place of a version guard (5.16).
struct KernelClient {
    shape: Shape,
    heard: Vec<Version>,
    src: Vec<u8>,
    spans: Vec<(usize, usize)>,
    value: Vec<u8>,
    keys: Keys,
    locks: &'static [String],
}

impl KernelClient {
    fn new(rows: u32, shape: Shape) -> KernelClient {
        KernelClient {
            shape,
            heard: vec![Version::ZERO; ix(rows)],
            src: Vec::with_capacity(STEP * 64),
            spans: Vec::with_capacity(STEP),
            value: Vec::with_capacity(64),
            keys: Keys::new(),
            locks: &[],
        }
    }

    /// One ask under `guard`: with `field` and PK3's shape a field write of
    /// `n` to the number `n`, else a whole-row set of `key` to row `n` of
    /// the shape.
    fn put(&mut self, key: &str, n: u32, guard: Guard<'_>, field: bool) {
        self.value.clear();
        let path: &[Step<'_>] = if field && self.shape == Shape::Field {
            best::value::put_int(&mut self.value, n);
            &[Step::Text("n")]
        } else {
            self.shape.row(&mut self.value, n);
            &[]
        };
        let mut r = Reader::new(&self.value);
        assert!(r.value(&mut self.keys).is_ok() && r.is_done(), "a value reads strictly");
        let at = self.src.len();
        put_ask_write(&mut self.src, Type::Update, &[Step::Text(key)], path, None, Some(&self.value), guard);
        self.spans.push((at, self.src.len()));
    }

    /// The asks of records `from` to `from + count` of the round, each
    /// guarded by the version last heard for its row, or under its lock.
    fn make(&mut self, a: &Asks, from: usize, count: usize) {
        self.src.clear();
        self.spans.clear();
        // The names live apart from the client, so a guard may borrow one
        // while the client writes. Chosen here, the guard reaches `put`'s
        // one writer of the bytes, so the plain side's ask costs what it
        // would with no lock side (the README's counts).
        let locks = self.locks;
        for c in from..from + count {
            let (k0, k1) = a.keys[c];
            let key = core::str::from_utf8(&a.src[k0..k1]).expect("a key is text");
            let guard = match locks.len() {
                0 => Guard::Version(self.heard[ix(a.rows[c])]),
                n => Guard::Lock(&locks[ix(a.rows[c]) % n], Version::new(1, 1).expect("a version")),
            };
            self.put(key, value_of(c), guard, true);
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
    /// PK6's batches sealed and appended, not yet committed.
    held: Vec<Vec<u8>>,
    /// Whether the asks are `count`'s lock side's.
    locks: bool,
}

impl Leader {
    /// A group that leads in term 1, holding `u0` to `u{rows-1}` of the
    /// shape, each set once by the writers in turn, through the door, and
    /// its client, who has heard each row's version (not timed). `after`
    /// sees the leader after each step of that, its sealed batch in
    /// `buffer`.
    fn new(writers: u64, rows: u32, shape: Shape, mut after: impl FnMut(&Leader)) -> (Leader, KernelClient) {
        let opts =
            GroupOpts { resource: [0; 16], group: 0, slots: SLOTS, held: (0, SLOTS), key: kernel::index::Key::FIXED };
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
            held: Vec::new(),
            locks: false,
        };
        l.g.step(&mut l.c, Input::Gained { term: 1, tail: &[] }, &mut l.fx);
        let mut cl = KernelClient::new(rows, shape);
        let mut t = [0u64; 8];
        for from in (0..rows).step_by(STEP) {
            cl.src.clear();
            cl.spans.clear();
            let to = (from + u32::try_from(STEP).expect("a step")).min(rows);
            for i in from..to {
                cl.put(&format!("u{i}"), i, Guard::Version(Version::ZERO), false);
            }
            l.step(&cl.src, &cl.spans, 0, &mut t);
            after(&l);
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
        let asks = self.read(src, spans, from, 0);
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
        // Under locks a row's second ask in a step is taken too, its notice folded (5.15).
        let n = self.fx.notices.len();
        assert!((n == taken || self.locks && n < taken) && self.fx.arena.is_empty(), "a notice a row taken, no bytes");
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

impl Leader {
    /// The ask read: the asks `spans` names in `src`, the first of them
    /// record `from + tag` of the round and answered with `tag`, the next
    /// with `tag + 1`, and so on, each with its writer's next number.
    fn read<'s>(&mut self, src: &'s [u8], spans: &[(usize, usize)], from: usize, tag: usize) -> Vec<Ask<'s>> {
        let mut asks = recycle(core::mem::take(&mut self.asks));
        for (k, &(a0, a1)) in spans.iter().enumerate() {
            let write = Reader::new(&src[a0..a1]).ask_write(&mut self.keys).expect("an ask reads");
            let w = u64::try_from(from + tag + k).expect("a record's number") % self.writers;
            let n = &mut self.numbers[usize::try_from(w).expect("a writer")];
            *n += 1;
            let parts = AskParts {
                stream: w + 1,
                number: *n,
                floor: n.saturating_sub(8),
                copy: 0,
                before: 0,
                count: 1,
                item: Item::Write(write),
            };
            let tag = u32::try_from(tag + k).expect("an ask's place in its steps");
            asks.push(Ask { reply: Reply { link: 1, tag, ask: *n, session: 3 }, parts });
        }
        asks
    }

    /// PK6's step: the asks of [`LAG`] steps, `spans` naming `LAG * STEP`
    /// of them in `src`, each step's read, judged, sealed and appended in
    /// turn; then one commit for all of them, the batches applied from
    /// their tail rows at once, oldest first, and one take. Each part's
    /// time is added to `t` as [`Leader::step`] adds it; the CRC is not
    /// timed alone here.
    fn step_lag(&mut self, src: &[u8], spans: &[(usize, usize)], from: usize, t: &mut [u64; 8]) {
        self.held.resize_with(LAG, Vec::new);
        for j in 0..LAG {
            let t0 = Instant::now();
            let asks = self.read(src, &spans[j * STEP..(j + 1) * STEP], from, j * STEP);
            let t1 = Instant::now();
            self.g.step(&mut self.c, Input::Asks(&asks), &mut self.fx);
            let t2 = Instant::now();
            core::mem::swap(&mut self.fx.batch, &mut self.held[j]);
            self.g.step(&mut self.c, Input::Seal { clock: self.index }, &mut self.fx);
            core::mem::swap(&mut self.fx.batch, &mut self.held[j]);
            let t3 = Instant::now();
            self.index += 1;
            self.g.step(&mut self.c, Input::Appended { index: self.index, term: 1 }, &mut self.fx);
            let t4 = Instant::now();
            self.asks = recycle(asks);
            for (k, (a, b)) in [(t0, t1), (t1, t2), (t2, t3), (t3, t4)].into_iter().enumerate() {
                t[k] += nanos(b - a);
            }
        }
        let t4 = Instant::now();
        self.g.step(&mut self.c, Input::Committed { index: self.index }, &mut self.fx);
        let t5 = Instant::now();
        // The caller hears the answers here, outside the clock.
        self.answers.clear();
        for a in &self.fx.answers {
            self.answers.push((a.reply.tag, if a.code == 0 { a.version } else { None }));
        }
        let t6 = Instant::now();
        let first = self.index + 1 - u64::try_from(LAG).expect("a few");
        for (j, data) in self.held.iter().enumerate() {
            let e = Entry { index: first + u64::try_from(j).expect("a few"), term: 1, data };
            self.g.step(&mut self.c, Input::Apply(e), &mut self.fx);
        }
        let t7 = Instant::now();
        self.g.step(&mut self.c, Input::Take, &mut self.fx);
        let t8 = Instant::now();
        let taken = self.answers.iter().filter(|a| a.1.is_some()).count();
        assert!(self.answers.len() == spans.len(), "every ask answered at the commit");
        assert!(self.fx.notices.len() == taken && self.fx.arena.is_empty(), "a notice an ask taken, with no bytes");
        self.taken += u64::try_from(taken).expect("a count");
        for (k, (a, b)) in [(t4, t5), (t6, t7), (t7, t8)].into_iter().enumerate() {
            t[k + 4] += nanos(b - a);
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
        cl.make(a, from, STEP);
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
    shape: Shape,
    heard: Vec<u64>,
    src: Vec<u8>,
}

impl BestClient {
    /// One ask: tag `k`, call id `call`, guarded by `guard`: with `field`
    /// and PK3's shape a field write of `n` to the number `n`, its path two
    /// text steps, else a whole-row set of `key` to row `n` of the shape.
    fn put(&mut self, k: usize, call: usize, key: &[u8], n: u32, guard: u64, field: bool) {
        self.src.push(ASK_WRITE);
        put_varint(&mut self.src, u64::try_from(k).expect("a tag"));
        put_varint(&mut self.src, u64::try_from(call).expect("a call id"));
        if field && self.shape == Shape::Field {
            self.src.extend_from_slice(&[0, 2, 1]);
            put_text(&mut self.src, key);
            self.src.push(1);
            put_text(&mut self.src, b"n");
            best::value::put_int(&mut self.src, n);
        } else {
            self.src.extend_from_slice(&[0, 1, 1]);
            put_text(&mut self.src, key);
            self.shape.row(&mut self.src, n);
        }
        self.src.push(GUARD_VERSION);
        put_varint(&mut self.src, guard);
    }

    fn make(&mut self, a: &Asks, from: usize) {
        self.src.clear();
        for k in 0..STEP {
            let c = from + k;
            let (k0, k1) = a.keys[c];
            let guard = self.heard[ix(a.rows[c])];
            self.put(k, c + 1, &a.src[k0..k1], value_of(c), guard, true);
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
    /// With `keep`, a copy of each step's batches, made outside the step's
    /// clock, for PK4's follower; else empty.
    keep: bool,
    kept: Vec<Vec<u8>>,
}

impl BestSide {
    /// Best's store of `u0` to `u{rows-1}` as `make_store` makes it with
    /// `O_SLOTS`, `O_WARM2` and `O_LEAN`, each row then set once through
    /// best's own pieces to row `i` of the shape, with `tags` a text, so
    /// both sides hold the same rows; and its client, who has heard each
    /// row's version (not timed). With `keep`, each step keeps a copy of
    /// its batches, and `after` sees them after each step of that.
    fn new(rows: u32, shape: Shape, keep: bool, mut after: impl FnMut(&BestSide)) -> (BestSide, BestClient) {
        let mut b = BestSide {
            st: best_store(rows),
            judge: Judge::new(ix(rows), false, false),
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
            keep,
            kept: Vec::new(),
        };
        let mut cl = BestClient { shape, heard: vec![0; ix(rows)], src: Vec::with_capacity(STEP * 64) };
        let mut t = [0u64; 5];
        for from in (0..rows).step_by(STEP) {
            cl.src.clear();
            let to = (from + u32::try_from(STEP).expect("a step")).min(rows);
            for i in from..to {
                cl.put(ix(i - from), ix(i) + 1, format!("u{i}").as_bytes(), i, 0, false);
            }
            b.step(&cl.src, &mut t);
            after(&b);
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
        if self.keep {
            self.kept.clear();
            self.kept.extend(self.batches.iter().cloned());
        }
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

/// Best's store of `u0` to `u{rows-1}`, as `make_store` makes it with
/// `O_SLOTS`, `O_WARM2` and `O_LEAN`: notices on, lean.
fn best_store(rows: u32) -> Store2 {
    let mut st = Store2::with_capacity(ix(rows));
    st.fill(rows);
    st.notify = true;
    st.shadowing = true;
    st.logend_here = true;
    st.warm_mode = 1;
    st.lean = true;
    st.slot_notes = false;
    st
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
fn clock_check(writers: &[u64], kernel: &[(i64, i64, i64)], best: i64) -> (String, bool) {
    let glue = |rest: i64| (0..=REST_BAR).contains(&rest);
    let mut ok = glue(best);
    let mut line = Vec::new();
    for (w, &(rest, crc, seal)) in writers.iter().zip(kernel) {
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
/// and in best's store, and each form took the same asks, refused by their
/// guard at most `most` in 10,000.
fn check_agree(groups: &[(&Group, &Chunks, u64)], b: &Store2, taken: u64, rows: u32, most: u64) {
    let (mut path, mut out) = (Vec::new(), Vec::new());
    for i in 0..rows {
        let key = format!("u{i}");
        path.clear();
        put_steps(&mut path, &[Step::Text(&key)]);
        let theirs = b.read(key.as_bytes()).expect("best holds the row");
        for &(g, c, w) in groups {
            let (_, ours) = g.read(c, &path, &mut out).expect("the kernel holds the row");
            assert!(ours == theirs, "{key}: the kernel with {w} writers and best differ");
        }
    }
    assert!(taken * 10_000 >= RECORDS * (10_000 - most) && taken < RECORDS, "{taken} taken of {RECORDS}");
}

/// Nanoseconds over a round's records, as picoseconds a record.
fn ps(ns: u64) -> i64 {
    i64::try_from(ns * 1000 / RECORDS).unwrap_or(i64::MAX)
}

/// The median of a frame's rounds' ratios, and their lowest and highest,
/// in thousandths.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Ratio {
    pub(crate) median: i64,
    pub(crate) low: i64,
    pub(crate) high: i64,
}

impl Ratio {
    fn of(ratios: Vec<i64>) -> Ratio {
        let (low, high) = (ratios.iter().min().copied().unwrap_or(0), ratios.iter().max().copied().unwrap_or(0));
        Ratio { median: median(ratios), low, high }
    }
}

/// What a whole-step frame read: at each writer count, the kernel's whole
/// step over best's; and the CRC alone over the first count's batches, in
/// picoseconds a record, the median of the rounds (PK5).
pub(crate) struct Whole {
    pub(crate) ratios: Vec<(u64, Ratio)>,
    pub(crate) crc: i64,
    pub(crate) clock: bool,
}

/// A whole-step frame: the kernel's whole step at each writer count of
/// `writers` over best's, in turn, round by round, on `rows` rows of the
/// shape. PK1's lines are printed as they were; another pin's lines start
/// with its name.
pub(crate) fn whole(pin: &str, a: &Asks, rows: u32, writers: &[u64], shape: Shape, most: u64) -> Whole {
    let pre = if pin == "PK1" { String::new() } else { format!("{pin} ") };
    let made = Instant::now();
    let mut leaders: Vec<(Leader, KernelClient)> =
        writers.iter().map(|&w| Leader::new(w, rows, shape, |_| {})).collect();
    let (mut best, mut bc) = BestSide::new(rows, shape, false, |_| {});
    println!(
        "{pin} frame: made {} group{} of {rows} rows through the door and best's store through its pieces in {} ms \
         (not timed)",
        writers.len(),
        if writers.len() == 1 { "" } else { "s" },
        made.elapsed().as_millis()
    );
    // One untimed round of each, then the check, then the timed rounds in
    // turn.
    let first: Vec<[u64; 10]> = leaders.iter_mut().map(|(l, cl)| kernel_round(l, cl, a, STEPS)).collect();
    let first_best = best_round(&mut best, &mut bc, a, STEPS);
    let groups: Vec<(&Group, &Chunks, u64)> = leaders.iter().map(|(l, _)| (&l.g, &l.c, l.writers)).collect();
    check_agree(&groups, &best.st, best.taken, rows, most);
    for (l, _) in &leaders {
        assert!(l.taken == best.taken, "the kernel with {} writers took {}, best {}", l.writers, l.taken, best.taken);
    }
    let (line, held) =
        clock_check(writers, &first.iter().map(kernel_clock).collect::<Vec<_>>(), best_rest(&first_best));
    assert!(
        held,
        "the clock check: some of the step runs outside its clock, or is counted twice ({line}; glue from 0 to {} \
         a record)",
        ns_of(REST_BAR)
    );
    println!("{pre}clock check: after the untimed round, a record: {line} (glue from 0 to {})", ns_of(REST_BAR));
    println!(
        "{pre}step check: after a round of each form, all {rows} rows agree in value, kernel and best, and each form \
         took {} of {RECORDS} asks, the rest refused by their version guard",
        best.taken
    );
    let forms = writers.len() + 1;
    let mut kt: Vec<Vec<[u64; 10]>> = vec![Vec::new(); writers.len()];
    let mut bt: Vec<[u64; 7]> = Vec::new();
    for r in 0..ROUNDS {
        let mut line = Vec::new();
        for k in 0..forms {
            let at = (r + k) % forms;
            if at < writers.len() {
                let (l, cl) = &mut leaders[at];
                kt[at].push(kernel_round(l, cl, a, STEPS));
            } else {
                bt.push(best_round(&mut best, &mut bc, a, STEPS));
            }
        }
        for (w, t) in writers.iter().zip(&kt) {
            line.push(format!("kernel {w} {}", ns_of(ps(t[r][..7].iter().sum()))));
        }
        line.push(format!("best {}", ns_of(ps(bt[r][..5].iter().sum()))));
        println!("{pre}step round {r:2}: {}", line.join(", "));
    }
    let best_whole = median(bt.iter().map(|b| ps(b[..5].iter().sum())).collect());
    let best_parts: Vec<String> = (0..BEST_PARTS.len())
        .map(|p| format!("{} {}", BEST_PARTS[p], ns_of(median(bt.iter().map(|b| ps(b[p])).collect()))))
        .collect();
    println!("{pre}best's whole step: median {} a record; {}", ns_of(best_whole), best_parts.join(", "));
    for (w, t) in writers.iter().zip(&kt) {
        let whole = median(t.iter().map(|p| ps(p[..7].iter().sum())).collect());
        let parts: Vec<String> = (0..PARTS.len())
            .map(|p| format!("{} {}", PARTS[p], ns_of(median(t.iter().map(|x| ps(x[p])).collect()))))
            .collect();
        let crc = median(t.iter().map(|x| ps(x[K_CRC])).collect());
        println!(
            "{pre}kernel's whole step, {w:2} writer{}: median {} a record; {}; of the seal, the CRC alone {} (timed \
             again outside the step's clock)",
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
    let (line, held) = clock_check(writers, &kernel, median(bt.iter().map(best_rest).collect()));
    let clock = verdict(
        &format!("{pre}clock check, the median of the rounds, a record: {line} (glue from 0 to {})", ns_of(REST_BAR)),
        held,
    );
    let ratios = writers
        .iter()
        .zip(&kt)
        .map(|(&w, t)| {
            let r = t.iter().zip(&bt).map(|(p, b)| thousandths(p[..7].iter().sum(), b[..5].iter().sum())).collect();
            (w, Ratio::of(r))
        })
        .collect();
    let crc = median(kt[0].iter().map(|x| ps(x[K_CRC])).collect());
    Whole { ratios, crc, clock }
}

/// PK1 or PK2's line at each writer count, against the bar 1.8. Gives
/// whether each count is under it.
pub(crate) fn whole_verdicts(pin: &str, what: &str, w: &Whole) -> bool {
    let mut ok = true;
    for &(writers, r) in &w.ratios {
        ok &= verdict(
            &format!(
                "{pin} at {writers:2} writer{}: {what}, median {} times (rounds {} to {}; bar {})",
                if writers == 1 { " " } else { "s" },
                times_of(r.median),
                times_of(r.low),
                times_of(r.high),
                times_of(PK1_BAR)
            ),
            r.median <= PK1_BAR,
        );
    }
    ok
}

/// PK4's follower: a group that never leads, which applies from their bytes
/// the batches a leading group seals, and its chunks and effects.
struct Follower {
    g: Group,
    c: Chunks,
    fx: Effects,
    index: u64,
}

impl Follower {
    fn new() -> Follower {
        let opts =
            GroupOpts { resource: [0; 16], group: 0, slots: SLOTS, held: (0, SLOTS), key: kernel::index::Key::FIXED };
        Follower { g: Group::new(&opts), c: Chunks::new(), fx: Effects::new(), index: 0 }
    }

    /// Applies the batch the leader sealed last, from its bytes, then
    /// takes. Gives the notices the take handed on.
    fn follow(&mut self, l: &Leader) -> usize {
        self.index += 1;
        assert!(self.index == l.index, "the follower applies each entry in turn");
        let e = Entry { index: l.index, term: 1, data: &l.buffer };
        self.g.step(&mut self.c, Input::Apply(e), &mut self.fx);
        self.g.step(&mut self.c, Input::Take, &mut self.fx);
        self.fx.notices.len()
    }
}

/// Best's follower: its store, as the leader's is made, which applies the
/// leader's batches from their bytes as its own apply thread does
/// (`engine.rs`): `Store::spans`, then `apply_spans` between `begin_batch`
/// and `end_batch`; then its take.
struct BestFollower {
    st: Store2,
    spans: Vec<Span>,
    dst: Vec<u8>,
}

impl BestFollower {
    fn follow(&mut self, batches: &[Vec<u8>]) -> u64 {
        let before = self.st.counts().0;
        self.st.begin_batch();
        for b in batches {
            Store::spans(b, &mut self.spans).expect("a batch reads");
            self.st.apply_spans(b, &self.spans);
        }
        self.st.end_batch();
        self.st.take(&mut self.dst).expect("a step's notices fit");
        self.st.counts().0 - before
    }
}

/// PK4: a follower's apply from bytes, the kernel's over best's, at one
/// writer and a million rows, in turn, round by round. Each side's leader
/// judges and seals the step outside the clock; then its follower applies
/// the step's batches and takes, inside it.
pub(crate) fn follower_frame(a: &Asks) -> Ratio {
    let made = Instant::now();
    let mut kf = Follower::new();
    let (mut l, mut cl) = Leader::new(1, ROWS, Shape::Whole, |l| {
        kf.follow(l);
    });
    let mut bf = BestFollower { st: best_store(ROWS), spans: Vec::new(), dst: vec![0; NOTICE_ROOM] };
    let (mut b, mut bc) = BestSide::new(ROWS, Shape::Whole, true, |b| {
        bf.follow(&b.kept);
    });
    println!(
        "PK4 frame: made a leading group and a follower of {ROWS} rows through the door, and best's leader and \
         follower through its pieces, in {} ms (not timed)",
        made.elapsed().as_millis()
    );
    let mut t = [0u64; 8];
    let mut bt = [0u64; 5];
    // One round of each, untimed, then the check, then the rounds in turn.
    let mut kround = |l: &mut Leader, cl: &mut KernelClient, kf: &mut Follower| {
        let mut ns = 0;
        let mut noticed = 0;
        for k in 0..STEPS {
            let from = k * STEP;
            cl.make(a, from, STEP);
            l.step(&cl.src, &cl.spans, from, &mut t);
            cl.hear(a, from, &l.answers);
            let f0 = Instant::now();
            noticed += kf.follow(l);
            ns += nanos(f0.elapsed());
        }
        (ns, noticed)
    };
    let mut bround = |b: &mut BestSide, bc: &mut BestClient, bf: &mut BestFollower| {
        let mut ns = 0;
        let mut applied = 0;
        for k in 0..STEPS {
            let from = k * STEP;
            bc.make(a, from);
            b.step(&bc.src, &mut bt);
            bc.hear(a, from, &b.v.answers);
            let f0 = Instant::now();
            applied += bf.follow(&b.kept);
            ns += nanos(f0.elapsed());
        }
        (ns, applied)
    };
    let (_, noticed) = kround(&mut l, &mut cl, &mut kf);
    let (_, applied) = bround(&mut b, &mut bc, &mut bf);
    check_agree(&[(&kf.g, &kf.c, 1)], &bf.st, b.taken, ROWS, 10);
    assert!(l.taken == b.taken, "the kernel took {}, best {}", l.taken, b.taken);
    let noticed = u64::try_from(noticed).expect("a count");
    assert!(noticed == l.taken && applied == b.taken, "each follower applied each record taken");
    println!(
        "PK4 check: after a round of each form, all {ROWS} rows agree in value, the kernel's follower and best's, and \
         each follower applied the {} records its leader took",
        b.taken
    );
    let (mut kns, mut bns, mut ratios) = (Vec::new(), Vec::new(), Vec::new());
    for r in 0..ROUNDS {
        let (k, bb) = if r % 2 == 0 {
            let k = kround(&mut l, &mut cl, &mut kf).0;
            (k, bround(&mut b, &mut bc, &mut bf).0)
        } else {
            let bb = bround(&mut b, &mut bc, &mut bf).0;
            (kround(&mut l, &mut cl, &mut kf).0, bb)
        };
        println!("PK4 round {r:2}: kernel's follower {}, best's {}", ns_of(ps(k)), ns_of(ps(bb)));
        kns.push(ps(k));
        bns.push(ps(bb));
        ratios.push(thousandths(k, bb));
    }
    println!(
        "PK4 apply from bytes and take, a record: the kernel's follower median {}, best's {}",
        ns_of(median(kns)),
        ns_of(median(bns))
    );
    Ratio::of(ratios)
}

/// PK6: the kernel at one writer with the commit [`LAG`] batches late, its
/// apply's time a record over the same kernel's with the commit at once,
/// in turn, round by round.
pub(crate) fn lag_frame(a: &Asks) -> Ratio {
    let made = Instant::now();
    let (mut now, mut ncl) = Leader::new(1, ROWS, Shape::Whole, |_| {});
    let (mut late, mut lcl) = Leader::new(1, ROWS, Shape::Whole, |_| {});
    println!(
        "PK6 frame: made two groups of {ROWS} rows through the door in {} ms (not timed)",
        made.elapsed().as_millis()
    );
    let lag_round = |l: &mut Leader, cl: &mut KernelClient| {
        let mut t = [0u64; 8];
        for k in 0..STEPS / LAG {
            let from = k * STEP * LAG;
            cl.make(a, from, STEP * LAG);
            l.step_lag(&cl.src, &cl.spans, from, &mut t);
            cl.hear(a, from, &l.answers);
        }
        t
    };
    let now_round = |l: &mut Leader, cl: &mut KernelClient| {
        let t = kernel_round(l, cl, a, STEPS);
        let mut p = [0u64; 8];
        p.copy_from_slice(&t[..8]);
        p
    };
    now_round(&mut now, &mut ncl);
    lag_round(&mut late, &mut lcl);
    // With the lag, a second ask of a row within the four steps is refused
    // by its guard, which a step at once takes: so the two groups' rows part
    // a little, and only what each took is checked. The same refusals show
    // that the lag is there: a late side that took as many asks as the side
    // at once would be committing at once, and PK6 would read near 1.0.
    for l in [&now, &late] {
        assert!(l.taken * 10_000 >= RECORDS * 9_990 && l.taken < RECORDS, "{} taken of {RECORDS}", l.taken);
    }
    assert!(
        late.taken < now.taken,
        "the lag is not there: the late side took {} asks, the side at once {}",
        late.taken,
        now.taken
    );
    println!(
        "PK6 check: after a round of each form, each answered every ask and handed on a notice for each it took, \
         and the lag's guards refused more: {RECORDS} asks, with the lag {} taken, with none {}",
        late.taken, now.taken
    );
    let (mut ratios, mut na, mut la) = (Vec::new(), Vec::new(), Vec::new());
    for r in 0..ROUNDS {
        let (n, l) = if r % 2 == 0 {
            let n = now_round(&mut now, &mut ncl);
            (n, lag_round(&mut late, &mut lcl))
        } else {
            let l = lag_round(&mut late, &mut lcl);
            (now_round(&mut now, &mut ncl), l)
        };
        println!(
            "PK6 round {r:2}: the apply with the commit at once {}, {LAG} batches late {}; whole step {} and {}",
            ns_of(ps(n[5])),
            ns_of(ps(l[5])),
            ns_of(ps(n[..7].iter().sum())),
            ns_of(ps(l[..7].iter().sum()))
        );
        na.push(ps(n[5]));
        la.push(ps(l[5]));
        ratios.push(thousandths(l[5], n[5]));
    }
    println!(
        "PK6 apply a record: with the commit at once median {}, {LAG} batches late {}",
        ns_of(median(na)),
        ns_of(median(la))
    );
    Ratio::of(ratios)
}

/// A pin pinned from its first green reading (DESIGN 5.6): its line, read
/// against its bar once the bar is written, or as the reading the bar
/// comes from until then. Gives whether it holds.
pub(crate) fn first_green(
    pin: &str,
    what: &str,
    reading: &str,
    value: i64,
    bar: Option<i64>,
    shown: fn(i64) -> String,
) -> bool {
    match bar {
        Some(bar) => verdict(&format!("{pin} {what}: {reading} (bar {})", shown(bar)), value <= bar),
        None => {
            println!(
                "read {pin} {what}: {reading} (no bar yet: it is pinned from its first green reading, DESIGN 5.6)"
            );
            true
        }
    }
}

/// One side alone for cachegrind: its store of `rows` rows made and one
/// untimed round run, then `steps` steps more. Two runs that differ only in `steps` give
/// the counts of the steps between them. The client makes and hears each
/// step's asks there too, so `kernel-client` and `best-client` run the
/// same round, then only the client's part of `steps` steps more: its asks
/// made, and the last step's answers heard again. A side's count less its
/// client's is the step's alone. `follower` and `follower-leader` run
/// PK4's frame at one writer: a leader and its follower through one
/// untimed round, then `steps` steps more, where only `follower` has the
/// follower apply each step's batch from its bytes and take; so
/// `follower`'s count less `follower-leader`'s is the follower's alone.
/// With `names` above 0, the kernel's sides are the lock side
/// ([`KernelClient`]), and each says how many fences its table holds.
pub(crate) fn count(a: &Asks, side: &str, writers: u64, steps: usize, rows: u32, names: u32) {
    // The lock names, kept for the run's whole life.
    let lock_names = |n: u32| Vec::leak((0..n).map(|i| format!("l{i}")).collect());
    assert!(steps <= STEPS, "at most {STEPS} steps");
    let fences = |g: &Group| {
        let mut n = 0u64;
        g.fences(&mut |_, _, _, _| n += 1);
        println!("count: {names} names, {n} fences");
    };
    match side {
        "kernel" | "kernel-client" => {
            let (mut l, mut cl) = Leader::new(writers, rows, Shape::Whole, |_| {});
            (cl.locks, l.locks) = (lock_names(names), names > 0);
            kernel_round(&mut l, &mut cl, a, STEPS);
            if side == "kernel" {
                kernel_round(&mut l, &mut cl, a, steps);
            } else {
                let last = (STEPS - 1) * STEP;
                for k in 0..steps {
                    cl.make(a, k * STEP, STEP);
                    cl.hear(a, last, black_box(&l.answers));
                }
            }
            println!("count: {side} with {writers} writers, {steps} steps after a round, {} asks taken", l.taken);
            fences(&l.g);
        }
        "best" | "best-client" if names == 0 => {
            let (mut b, mut cl) = BestSide::new(rows, Shape::Whole, false, |_| {});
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
        "follower" | "follower-leader" => {
            let mut kf = Follower::new();
            let (mut l, mut cl) = Leader::new(1, rows, Shape::Whole, |l| {
                kf.follow(l);
            });
            (cl.locks, l.locks) = (lock_names(names), names > 0);
            let mut part = [0u64; 8];
            for k in 0..STEPS + steps {
                let from = (k % STEPS) * STEP;
                cl.make(a, from, STEP);
                l.step(&cl.src, &cl.spans, from, &mut part);
                cl.hear(a, from, &l.answers);
                if k < STEPS || side == "follower" {
                    black_box(kf.follow(&l));
                }
            }
            println!("count: {side}, {steps} steps after a round, {} asks taken", l.taken);
            fences(&l.g);
        }
        _ => panic!(
            "count: the side is kernel, kernel-client, best, best-client, follower or follower-leader, not {side}, and best's take no names"
        ),
    }
}
