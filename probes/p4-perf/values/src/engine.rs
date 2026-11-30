//! The kernel's step and its threads, for one group, without Node.
//!
//! Copied from probes/p4-perf/rust/src/engine.rs, which moved the baseline's
//! step (probes/p4-rust-judge) out of lib.rs and gave each way an option
//! bit. The stacked form keeps the Rust side's ways that helped (judging in
//! place, the slot store, the gate, the link thread that reads the asks,
//! huge pages, hashing first) and adds, each behind a bit:
//! - from probes/p4-perf/main: lean notices while nothing listens
//!   (`O_LEAN`), the fairness rule for method calls (`O_HOLD`), and a wake
//!   only when JavaScript has taken since the last one, in every mode, so
//!   the main thread can wait instead of polling (`run`'s `armed`);
//! - from probes/p4-perf/reads: the row's slot in each notice
//!   (`O_SLOTNOTE`) and written numbers spread by a hash (`O_HASHED`).
//!
//! Each call already brings its row up (`O_ROWS`, the baseline page's way
//! not asked, kept by probes/p4-perf/rust). New here, a dial: a busy kernel
//! may wake JavaScript at most once in a set time (`WakeRule::coalesce`).
//! The apply on a second thread (way 3) and prefetch instructions (way 5e)
//! are gone: neither helped beside the others, and 5e needed `unsafe` in the
//! kernel.

use crate::judge::{
    self, Ask, Feeder, Judge, Verdicts, ASK_CALL, ASK_REFUSED, ASK_WRITE, GUARD_VERSION, NO_ROW, PLANT_APPLIED,
};
use crate::kernel::{Batcher, Commit, Op};
use crate::rows::Rows;
use crate::store::{Span, Store};
use crate::store2::Store2;
use crate::value::{put_text, put_varint};
use std::collections::BTreeMap;
use std::sync::atomic::{fence, AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{channel, sync_channel, Receiver, Sender, SyncSender};
use std::sync::{Arc, Mutex, MutexGuard, RwLock, RwLockReadGuard, RwLockWriteGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Each call brings its row up (the baseline page's second way not asked).
pub const O_ROWS: u32 = 2;
/// Way 1: records written in place, applied from the judge's parts.
pub const O_INPLACE: u32 = 4;
/// Way 2: the slot store.
pub const O_SLOTS: u32 = 8;
/// Way 5b: `take` reads a counter before it tries the store's lock.
pub const O_GATE: u32 = 16;
/// Way 5c: the stand-in network makes the asks on a thread of its own.
pub const O_LINK: u32 = 32;
/// Keep the planted mistake's second table of versions always, as the
/// baseline did (it costs a write a record to a table of every row).
pub const O_TABLE: u32 = 64;
/// Way 5a: huge pages for the store's big tables (the boundary asks).
pub const O_HUGE: u32 = 128;
/// Way 5d (with way 2): hash a step's keys first, then touch their rows.
pub const O_WARM2: u32 = 256;
/// Way 5f (with way 5c): the link thread also reads the asks, so the
/// kernel gets each ask's parts and does not parse it.
pub const O_PREPARSE: u32 = 1024;
/// Lean notices (with way 2): flags, key and version only, for while
/// nothing listens to the source (probes/p4-perf/main).
pub const O_LEAN: u32 = 2048;
/// Each notice carries the row's slot (with way 2; probes/p4-perf/reads).
pub const O_SLOTNOTE: u32 = 4096;
/// The fairness rule: a call holds its row's place in line
/// (probes/p4-perf/main).
pub const O_HOLD: u32 = 8192;
/// The written numbers are a hash of the write's count (probes/p4-perf/reads).
pub const O_HASHED: u32 = 16384;

/// The Rust side's ways that helped, together: 4 | 8 | 16 | 32 | 128 | 256 |
/// 1024 (probes/p4-perf/rust's stack).
pub const O_STACK: u32 = O_INPLACE | O_SLOTS | O_GATE | O_LINK | O_HUGE | O_WARM2 | O_PREPARSE;

/// One step's asks from the link thread: their bytes, and their parts when
/// the link read them (way 5f).
type Asks = (Vec<u8>, Vec<Ask>);

/// One step's answers for the link thread: tag, version (or refused), and
/// who hears it (`ANS_NET`, `ANS_CALL`, or the row of a write that waited).
type Answers = Vec<(u64, u64, u64)>;

/// A function that wakes the JavaScript thread.
#[derive(Clone)]
pub struct Waker(pub Arc<dyn Fn() + Send + Sync>);

impl std::fmt::Debug for Waker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Waker")
    }
}

/// Counters both threads write, read by `stats`.
pub const C_STEPS: usize = 0;
pub const C_BUSY: usize = 1;
pub const C_JS_JUDGE: usize = 2;
pub const C_MAKE: usize = 3;
pub const C_JUDGE: usize = 4;
pub const C_COMMIT: usize = 5;
pub const C_OUT: usize = 6;
pub const C_ANSWER: usize = 7;
pub const C_RECORDS: usize = 8;
pub const C_NET_OK: usize = 9;
pub const C_NET_NO: usize = 10;
pub const C_JS_OK: usize = 11;
pub const C_JS_NO: usize = 12;
pub const C_JS_REFUSED: usize = 13;
pub const C_CALLS: usize = 14;
pub const C_LATE_MAX: usize = 15;
pub const C_WAIT: usize = 16;
pub const C_BATCHES: usize = 17;
pub const C_TAKES: usize = 18;
pub const C_HANDINS: usize = 19;
pub const C_GETS: usize = 20;
pub const C_WALL: usize = 21;
/// Way 5c: time the kernel waited for the link thread's asks.
pub const C_LINK_WAIT: usize = 22;
/// Way 5c: time the link thread spent making asks.
pub const C_LINK_MAKE: usize = 23;
/// Parts of judging the network's writes: reading the asks, and finding
/// their rows (the rest is the test and the record).
pub const C_PARSE: usize = 24;
pub const C_LOOKUP: usize = 25;
/// Wakes sent to JavaScript.
pub const C_WAKES: usize = 26;
/// The fairness rule: asks held behind a call on their row, the steps they
/// waited in all, the longest wait, calls refused at once in Rust, holds
/// that ended by the clock.
pub const C_HELD: usize = 27;
pub const C_HELD_WAIT: usize = 28;
pub const C_HELD_MAX: usize = 29;
pub const C_CALL_NO: usize = 30;
pub const C_HOLD_TIMEOUT: usize = 31;
/// Calls that came from the network.
pub const C_CALLS_IN: usize = 32;
pub const NC: usize = 33;

/// The calls, for JavaScript to take.
#[derive(Debug, Default)]
pub struct OutQ {
    pub calls: Vec<u8>,
    pub ncalls: u64,
}

/// State the kernel's threads and the JavaScript thread share. Aligned to
/// 128 bytes so that it starts on a cache line of its own, away from the
/// counts of the `Arc` that holds it, which every take clones
/// (probes/p4-perf/main found a polling main thread slowed the kernel
/// thread through that line).
#[derive(Debug)]
#[repr(align(128))]
pub struct Shared {
    pub opts: u32,
    pub store: RwLock<Box<dyn Rows>>,
    pub out: Mutex<OutQ>,
    pub inbox: Mutex<Vec<u8>>,
    pub readers: AtomicU32,
    pub committed: AtomicU64,
    /// Steps whose output is out (applied), and those JavaScript took.
    pub steps_out: AtomicU64,
    pub steps_taken: AtomicU64,
    pub taken: AtomicU64,
    pub stop: AtomicBool,
    /// JavaScript has taken since the last wake: the kernel may wake it
    /// again (for the wake that comes only when it has).
    pub armed: AtomicBool,
    /// The wake rule uses `armed`. Only then does a take write it.
    pub arming: AtomicBool,
    pub c: [AtomicU64; NC],
}

pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl Shared {
    /// The shared state over a store.
    pub fn new(opts: u32, store: Box<dyn Rows>) -> Self {
        Shared {
            opts,
            store: RwLock::new(store),
            out: Mutex::new(OutQ::default()),
            inbox: Mutex::new(Vec::new()),
            readers: AtomicU32::new(0),
            committed: AtomicU64::new(0),
            steps_out: AtomicU64::new(0),
            steps_taken: AtomicU64::new(0),
            taken: AtomicU64::new(0),
            stop: AtomicBool::new(false),
            armed: AtomicBool::new(true),
            arming: AtomicBool::new(false),
            c: std::array::from_fn(|_| AtomicU64::new(0)),
        }
    }
    pub fn add(&self, i: usize, v: u64) {
        self.c[i].fetch_add(v, Ordering::Relaxed);
    }
    pub fn read(&self) -> RwLockReadGuard<'_, Box<dyn Rows>> {
        self.readers.fetch_add(1, Ordering::Relaxed);
        let g = self.store.read().unwrap_or_else(std::sync::PoisonError::into_inner);
        self.readers.fetch_sub(1, Ordering::Relaxed);
        g
    }
    pub fn write(&self) -> RwLockWriteGuard<'_, Box<dyn Rows>> {
        self.store.write().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    /// The store for `take`, if no one holds it and no batch is part
    /// applied: `take` tells nothing rather than wait (as P4-bytes).
    pub fn try_whole(&self) -> Option<RwLockWriteGuard<'_, Box<dyn Rows>>> {
        let st = match self.store.try_write() {
            Ok(st) => st,
            Err(std::sync::TryLockError::Poisoned(e)) => e.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) => return None,
        };
        (!st.in_batch()).then_some(st)
    }
    /// Applies one committed batch in chunks of 8 records, letting the main
    /// thread's reads in between (as P4-bytes's apply thread).
    fn apply_chunked(&self, b: &[u8], spans: &mut Vec<Span>) {
        if Store::spans(b, spans).is_err() {
            return;
        }
        let mut i = 0;
        loop {
            let mut st = self.write();
            if i == 0 {
                st.begin_batch();
            }
            let end = (i + 8).min(spans.len());
            st.apply_spans(b, &spans[i..end]);
            i = end;
            if i == spans.len() {
                st.end_batch();
                return;
            }
            drop(st);
            if self.readers.load(Ordering::Relaxed) > 0 {
                std::thread::yield_now();
            }
        }
    }
    /// Way 1: applies a step's records from the judge's ops, batch by batch,
    /// in chunks of 8 records, as `apply_chunked`.
    fn apply_ops_chunked(&self, batches: &[Vec<u8>], ops: &[Op]) {
        let mut i = 0;
        while i < ops.len() {
            let b = ops[i].batch;
            let mut end_b = i;
            while end_b < ops.len() && ops[end_b].batch == b {
                end_b += 1;
            }
            let mut j = i;
            loop {
                let mut st = self.write();
                if j == i {
                    st.begin_batch();
                }
                let end = (j + 8).min(end_b);
                st.apply_ops(batches, &ops[j..end]);
                j = end;
                if j == end_b {
                    st.end_batch();
                    break;
                }
                drop(st);
                if self.readers.load(Ordering::Relaxed) > 0 {
                    std::thread::yield_now();
                }
            }
            i = end_b;
        }
    }
}

pub fn ns(d: Duration) -> u64 {
    u64::try_from(d.as_nanos()).unwrap_or(u64::MAX)
}

pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// A call's hold on its row: the call's tag, the step it began, and the
/// asks that came for the row since (with the step each came in).
#[derive(Debug, Default)]
struct Hold {
    tag: u64,
    since: u64,
    queue: Vec<(u64, Vec<u8>)>,
}

/// A planted mistake for the check: the hold does not hold writes.
pub const PLANT_NOHOLD: u32 = 4;
/// Who hears an answer: a network write of this step (by its tag), or a
/// call (by its tag); any other value is the row of a network write that
/// waited behind a call.
const ANS_NET: u64 = u64::MAX;
const ANS_CALL: u64 = u64::MAX - 1;

/// The kernel's own state: owned by its thread while it runs, else by the
/// thread that set it up (the check's steps run inline).
#[derive(Debug)]
pub struct Kernel {
    pub opts: u32,
    pub judge: Judge,
    pub feeder: Feeder,
    commit: Commit,
    batcher: Batcher,
    ops: Vec<Op>,
    arrive: Vec<u8>,
    inbox: Vec<u8>,
    asks: Vec<Ask>,
    keys: Vec<(usize, usize)>,
    rows: Vec<u32>,
    hs: Vec<u32>,
    rec: Vec<u8>,
    v: Verdicts,
    /// Who hears each answer, beside `v.answers`.
    kinds: Vec<u64>,
    calls: Vec<u8>,
    ncalls: u64,
    batches: Vec<Vec<u8>>,
    spans: Vec<Span>,
    /// Steps made; the thread that applies counts those it applied in `steps_out`.
    pub steps_sent: u64,
    call_spans: Vec<(usize, usize, u32)>,
    call_parts: Vec<u8>,
    /// Way 5c, while the kernel's thread runs: the link thread's asks.
    link: Option<Link>,
    logend_in_store: bool,
    /// The fairness rule (`O_HOLD`): a call holds its row from when it
    /// arrives until its write (or JavaScript's refusal) is judged; asks on
    /// a held row wait in its queue, in the order they came; a hold ends
    /// after `hold_steps` steps in any case.
    hold: bool,
    pub hold_steps: u64,
    held: Vec<bool>,
    holds: BTreeMap<u32, Hold>,
    call_rows: BTreeMap<u64, u32>,
    step_no: u64,
}

/// Way 5c: the channels to the link thread.
#[derive(Debug)]
struct Link {
    asks: Receiver<Asks>,
    spent: Sender<Asks>,
    answers: Sender<Answers>,
}

/// Advice about memory ranges, given as (address, length).
pub type Advise<'a> = dyn Fn(&[(usize, usize)]) + 'a;

/// The store for `rows` rows, in the form the options name, filled as P4's
/// setup fills it. `advise` is told the big tables before they are filled
/// (way 5a: huge pages must be asked for before the memory is first touched).
pub fn make_store(rows: u32, opts: u32, advise: &Advise<'_>) -> Box<dyn Rows> {
    if opts & O_SLOTS != 0 {
        let mut st = Store2::with_capacity(rows as usize);
        advise(&Rows::regions(&st));
        st.fill(rows);
        st.notify = true;
        st.shadowing = true;
        st.logend_here = true;
        st.warm_mode = u8::from(opts & O_WARM2 != 0);
        st.lean = opts & O_LEAN != 0;
        st.slot_notes = opts & O_SLOTNOTE != 0;
        Box::new(st)
    } else {
        let mut st = Store::with_capacity(rows as usize);
        advise(&Rows::regions(&st));
        st.fill(rows);
        st.notify = true;
        st.shadowing = true;
        Box::new(st)
    }
}

/// The store's read guard, kept while judging only when the store holds the
/// versions at the log end (way 2).
type Guard<'a> = Option<RwLockReadGuard<'a, Box<dyn Rows>>>;

impl Kernel {
    /// A kernel over `rows` rows (and the store `sh` holds, made by
    /// `make_store` with the same options).
    pub fn new(sh: &Arc<Shared>, rows: u32, permille: u32, stale: u64, opts: u32) -> Self {
        let in_store = sh.read().holds_logend();
        let hold = opts & O_HOLD != 0;
        let mut feeder = Feeder::new(rows, permille, stale);
        feeder.hashed = opts & O_HASHED != 0;
        Kernel {
            opts,
            judge: Judge::new(rows as usize, !in_store, opts & O_TABLE != 0),
            feeder,
            commit: Commit::default(),
            batcher: Batcher::default(),
            ops: Vec::new(),
            arrive: Vec::new(),
            inbox: Vec::new(),
            asks: Vec::new(),
            keys: Vec::new(),
            rows: Vec::new(),
            hs: Vec::new(),
            rec: Vec::new(),
            v: Verdicts::default(),
            kinds: Vec::new(),
            calls: Vec::new(),
            ncalls: 0,
            batches: Vec::new(),
            spans: Vec::new(),
            steps_sent: 0,
            call_spans: Vec::new(),
            call_parts: Vec::new(),
            link: None,
            logend_in_store: in_store,
            hold,
            hold_steps: 64,
            held: vec![false; if hold { rows as usize } else { 0 }],
            holds: BTreeMap::new(),
            call_rows: BTreeMap::new(),
            step_no: 0,
        }
    }

    /// A row's version at the log end, wherever it lives.
    pub fn logend(&self, st: &dyn Rows, row: usize) -> u64 {
        if self.logend_in_store {
            st.logend(u32::try_from(row).unwrap_or(u32::MAX))
        } else {
            self.judge.versions.get(row).copied().unwrap_or(0)
        }
    }

    /// Asks the planted mistake's table be kept from now on.
    pub fn keep_applied(&mut self) {
        if self.judge.applied.is_empty() {
            self.judge.applied = vec![0; self.judge.rows];
        }
    }

    /// The store's guard for judging, when it holds the log end.
    fn guard<'a>(&self, sh: &'a Shared) -> Guard<'a> {
        self.logend_in_store.then(|| sh.read())
    }

    /// A row's version at the log end, as the judge reads it.
    fn cur(&self, st: Option<&dyn Rows>, row: u32) -> u64 {
        let r = row as usize;
        if row == NO_ROW {
            0
        } else if self.judge.plant == PLANT_APPLIED {
            self.judge.applied[r]
        } else if let Some(st) = st {
            st.logend(row)
        } else {
            self.judge.versions[r]
        }
    }

    /// Judges every ask in `src`: writes are judged, calls go up,
    /// JavaScript's refusals are answered.
    fn judge_all(&mut self, sh: &Shared, src: &[u8], from_js: bool) {
        let t0 = Instant::now();
        parse_all(src, &mut self.asks);
        self.judge_parsed(sh, src, from_js, t0);
    }

    /// Judges the asks in `self.asks`, read from `src` since `t0`.
    fn judge_parsed(&mut self, sh: &Shared, src: &[u8], from_js: bool, t0: Instant) {
        self.keys.clear();
        for a in &self.asks {
            self.keys.push(if a.kind == ASK_REFUSED { (0, 0) } else { a.key });
        }
        let t1 = Instant::now();
        let st = sh.read();
        st.find_all(src, &self.keys, &mut self.hs, &mut self.rows);
        if !from_js {
            sh.add(C_PARSE, ns(t1 - t0));
            sh.add(C_LOOKUP, ns(t1.elapsed()));
        }
        // The store's lock is kept while judging only when it holds the
        // versions at the log end (way 2).
        let g: Guard<'_> = if self.logend_in_store {
            Some(st)
        } else {
            drop(st);
            None
        };
        let now = if self.opts & O_INPLACE != 0 { now_ms() } else { 0 };
        let kind = if from_js { ANS_CALL } else { ANS_NET };
        for j in 0..self.asks.len() {
            let a = self.asks[j];
            let row = self.rows[j];
            if !from_js && a.kind == ASK_CALL {
                sh.add(C_CALLS_IN, 1);
            }
            self.one(sh, g.as_deref().map(|b| &**b), src, &a, row, from_js, kind, now);
        }
    }

    /// Pushes `kind` for every answer made since `n0`.
    fn kinds_to(&mut self, n0: usize, kind: u64) {
        for _ in n0..self.v.answers.len() {
            self.kinds.push(kind);
        }
    }

    /// One ask, as it arrives (or as it leaves a hold).
    #[allow(clippy::too_many_arguments)] // the ask, where it came from, and the store
    fn one(
        &mut self,
        sh: &Shared,
        st: Option<&dyn Rows>,
        src: &[u8],
        a: &Ask,
        row: u32,
        from_js: bool,
        kind: u64,
        now: u64,
    ) {
        let n0 = self.v.answers.len();
        match a.kind {
            ASK_WRITE => {
                // (Planted mistake 4: the hold lets the row's writes through.)
                if self.hold && !from_js && row != NO_ROW && self.held[row as usize] && self.judge.plant != PLANT_NOHOLD
                {
                    self.queue_ask(sh, src, a, row);
                    return;
                }
                let cur = self.cur(st, row);
                if let Some((seq, stream)) = self.judge.decide(src, a, row, cur, from_js, &mut self.v) {
                    match st {
                        Some(st) => st.set_logend(row, seq),
                        None => self.judge.versions[row as usize] = seq,
                    }
                    if self.opts & O_INPLACE != 0 {
                        self.ops.push(Judge::encode_in_place(src, a, row, seq, stream, now, &mut self.batcher));
                    } else {
                        self.judge.encode(src, a, seq, stream, &mut self.rec);
                    }
                }
                self.kinds_to(n0, kind);
                if from_js && self.hold {
                    self.release_call(sh, st, a.tag, now);
                }
            }
            ASK_REFUSED => {
                self.v.answers.push((a.tag, judge::REFUSED));
                self.kinds_to(n0, kind);
                sh.add(C_JS_REFUSED, 1);
                if self.hold {
                    self.release_call(sh, st, a.tag, now);
                }
            }
            ASK_CALL => {
                if self.hold && row != NO_ROW {
                    let r = row as usize;
                    if self.held[r] {
                        self.queue_ask(sh, src, a, row);
                        return;
                    }
                    // The call's guard is a built-in check: judged here,
                    // when the call arrives. A call that names a version
                    // gone is refused at once and never goes up.
                    if self.cur(st, row) != a.guard {
                        self.v.answers.push((a.tag, judge::REFUSED));
                        self.kinds_to(n0, ANS_CALL);
                        sh.add(C_CALL_NO, 1);
                        return;
                    }
                    self.held[r] = true;
                    self.holds.insert(row, Hold { tag: a.tag, since: self.step_no, queue: Vec::new() });
                    self.call_rows.insert(a.tag, row);
                }
                // Up to JavaScript as it is: tag, call id, key, row, guard, argument.
                let start = self.calls.len();
                let c = &mut self.calls;
                put_varint(c, a.tag);
                put_varint(c, a.call);
                put_text(c, &src[a.key.0..a.key.1]);
                put_varint(c, if row == NO_ROW { 0 } else { u64::from(row) });
                put_varint(c, a.guard);
                put_varint(c, a.arg);
                self.ncalls += 1;
                if self.opts & O_ROWS != 0 {
                    self.call_spans.push((start, self.calls.len(), row));
                }
            }
            _ => {}
        }
    }

    /// Puts an ask in the queue of its row's hold. Asks are read again from
    /// their bytes when they leave it, so a copy of the one ask is kept.
    fn queue_ask(&mut self, sh: &Shared, src: &[u8], a: &Ask, row: u32) {
        let mut b = Vec::with_capacity(64);
        b.push(a.kind);
        put_varint(&mut b, a.tag);
        match a.kind {
            ASK_WRITE => {
                put_varint(&mut b, a.call);
                b.extend_from_slice(&src[a.change.0..a.change.1]);
                b.push(GUARD_VERSION);
                put_varint(&mut b, a.guard);
            }
            _ => {
                put_varint(&mut b, a.call);
                b.extend_from_slice(&[1, 1]);
                put_text(&mut b, &src[a.key.0..a.key.1]);
                b.push(GUARD_VERSION);
                put_varint(&mut b, a.guard);
                put_varint(&mut b, a.arg);
            }
        }
        let step = self.step_no;
        if let Some(h) = self.holds.get_mut(&row) {
            h.queue.push((step, b));
        }
        sh.add(C_HELD, 1);
    }

    /// A call's write (or its refusal) was judged: its row is free.
    fn release_call(&mut self, sh: &Shared, st: Option<&dyn Rows>, tag: u64, now: u64) {
        if let Some(row) = self.call_rows.remove(&tag) {
            self.release_row(sh, st, row, now);
        }
    }

    /// Ends the hold on `row` and judges the asks that waited, in the order
    /// they came. A call among them holds the row again, and the asks after
    /// it go on waiting, behind it.
    fn release_row(&mut self, sh: &Shared, st: Option<&dyn Rows>, row: u32, now: u64) {
        let Some(h) = self.holds.remove(&row) else { return };
        self.held[row as usize] = false;
        for (since, b) in h.queue {
            let waited = self.step_no - since;
            sh.add(C_HELD_WAIT, waited);
            sh.c[C_HELD_MAX].fetch_max(waited, Ordering::Relaxed);
            if self.held[row as usize] {
                if let Some(h2) = self.holds.get_mut(&row) {
                    h2.queue.push((since, b));
                }
                continue;
            }
            let Some((a, _)) = judge::parse(&b, 0) else { continue };
            let kind = if a.kind == ASK_WRITE { u64::from(row) } else { ANS_CALL };
            self.one(sh, st, &b, &a, row, false, kind, now);
        }
    }

    /// Holds that began `hold_steps` steps ago or more end: their asks are
    /// judged, and the call's write, if it comes, is judged as any other.
    fn time_out_holds(&mut self, sh: &Shared) {
        let due: Vec<(u32, u64)> = self
            .holds
            .iter()
            .filter(|(_, h)| h.since + self.hold_steps <= self.step_no)
            .map(|(&r, h)| (r, h.tag))
            .collect();
        if due.is_empty() {
            return;
        }
        let g = self.guard(sh);
        let now = if self.opts & O_INPLACE != 0 { now_ms() } else { 0 };
        for (row, tag) in due {
            self.call_rows.remove(&tag);
            self.release_row(sh, g.as_deref().map(|b| &**b), row, now);
            sh.add(C_HOLD_TIMEOUT, 1);
        }
    }

    /// One step: JavaScript's writes, then `n` writes from the network,
    /// judged, committed and applied.
    pub fn step(&mut self, sh: &Shared, n: u32) -> u32 {
        let ta = Instant::now();
        self.rec.clear();
        self.v.clear();
        self.kinds.clear();
        self.calls.clear();
        self.ncalls = 0;
        self.call_spans.clear();
        self.ops.clear();
        {
            let mut ib = lock(&sh.inbox);
            std::mem::swap(&mut self.inbox, &mut *ib);
        }
        let before = self.judge.counts;
        if !self.inbox.is_empty() {
            let inbox = std::mem::take(&mut self.inbox);
            self.judge_all(sh, &inbox, true);
            self.inbox = inbox;
            self.inbox.clear();
        }
        if self.hold && !self.holds.is_empty() {
            self.time_out_holds(sh);
        }
        let tb = Instant::now();
        let mut arrive = std::mem::take(&mut self.arrive);
        arrive.clear();
        let mut link_wait = 0;
        let mut parsed = false;
        match &self.link {
            Some(l) => {
                let w = Instant::now();
                if let Ok((b, asks)) = l.asks.recv() {
                    parsed = self.opts & O_PREPARSE != 0;
                    let old_b = std::mem::replace(&mut arrive, b);
                    let old_a = if parsed { std::mem::replace(&mut self.asks, asks) } else { asks };
                    let _ = l.spent.send((old_b, old_a));
                }
                link_wait = ns(w.elapsed());
            }
            None => self.feeder.make(n, &mut arrive),
        }
        let tc = Instant::now();
        if parsed {
            self.judge_parsed(sh, &arrive, false, tc);
        } else {
            self.judge_all(sh, &arrive, false);
        }
        self.arrive = arrive;
        let td = Instant::now();
        let count = self.v.records;
        let mut batches = std::mem::take(&mut self.batches);
        batches.clear();
        if self.opts & O_INPLACE != 0 {
            // Way 1: the records are already in their batches; close the last.
            self.batcher.close(now_ms());
            std::mem::swap(&mut batches, &mut self.batcher.done);
        } else if count > 0 && self.commit.hand_in(&self.rec, count, now_ms(), |b| batches.push(b)).is_err() {
            batches.clear(); // cannot happen: the judge wrote whole records
        }
        let te = Instant::now();
        let nb = batches.len() as u64;
        if self.opts & O_INPLACE != 0 {
            sh.apply_ops_chunked(&batches, &self.ops);
        } else {
            let mut spans = std::mem::take(&mut self.spans);
            for b in &batches {
                sh.apply_chunked(b, &mut spans);
            }
            self.spans = spans;
        }
        if self.opts & O_ROWS != 0 && !self.call_spans.is_empty() {
            // Each call brings its row up, as applied now, which is what
            // data holds once it is told of this step.
            let st = sh.read();
            self.call_parts.clear();
            for &(a, b, row) in &self.call_spans {
                self.call_parts.extend_from_slice(&self.calls[a..b]);
                match st.live_ver(row as usize) {
                    Some((v, ver)) => {
                        put_text(&mut self.call_parts, v);
                        put_varint(&mut self.call_parts, ver);
                    }
                    None => {
                        put_varint(&mut self.call_parts, 0);
                        put_varint(&mut self.call_parts, 0);
                    }
                }
            }
            drop(st);
            std::mem::swap(&mut self.calls, &mut self.call_parts);
        }
        {
            let mut q = lock(&sh.out);
            q.calls.extend_from_slice(&self.calls);
            q.ncalls += self.ncalls;
            sh.steps_out.fetch_add(1, Ordering::Release);
        }
        sh.committed.fetch_add(nb, Ordering::Release);
        if !self.judge.applied.is_empty() {
            for (&r, &s) in self.v.ids.iter().zip(self.v.seqs.iter()) {
                self.judge.applied[r as usize] = s;
            }
        }
        let tf = Instant::now();
        match &self.link {
            Some(l) => {
                let _ = l.answers.send(
                    self.v.answers.iter().zip(self.kinds.iter()).map(|(&(tag, seq), &k)| (tag, seq, k)).collect(),
                );
            }
            None => {
                for (&(tag, seq), &k) in self.v.answers.iter().zip(self.kinds.iter()) {
                    answer(&mut self.feeder, tag, seq, k);
                }
            }
        }
        let tg = Instant::now();
        if self.opts & O_INPLACE != 0 {
            // The spent batches keep their memory for the next steps.
            self.batcher.pool.append(&mut batches);
        }
        self.batches = batches;
        self.steps_sent += 1;
        self.step_no += 1;
        let after = self.judge.counts;
        sh.add(C_STEPS, 1);
        sh.add(C_JS_JUDGE, ns(tb - ta));
        sh.add(C_MAKE, ns(tc - tb));
        sh.add(C_LINK_WAIT, link_wait);
        sh.add(C_JUDGE, ns(td - tc));
        sh.add(C_COMMIT, ns(te - td));
        sh.add(C_OUT, ns(tf - te));
        sh.add(C_ANSWER, ns(tg - tf));
        sh.add(C_BUSY, ns(tg - ta) - link_wait);
        sh.add(C_RECORDS, u64::from(count));
        sh.add(C_NET_OK, after[0] - before[0]);
        sh.add(C_NET_NO, after[1] - before[1]);
        sh.add(C_JS_OK, after[2] - before[2]);
        sh.add(C_JS_NO, after[3] - before[3]);
        sh.add(C_CALLS, self.ncalls);
        sh.add(C_BATCHES, nb);
        count
    }
}

/// The feeder hears one answer, by who it is for.
fn answer(f: &mut Feeder, tag: u64, seq: u64, kind: u64) {
    match kind {
        ANS_NET => f.answer(tag, seq, false),
        ANS_CALL => f.answer(tag, seq, true),
        r => f.answer_row(u32::try_from(r).unwrap_or(u32::MAX), seq),
    }
}

/// Reads every ask in `src` into `asks`.
fn parse_all(src: &[u8], asks: &mut Vec<Ask>) {
    asks.clear();
    let mut p = 0;
    while p < src.len() {
        match judge::parse(src, p) {
            Some((a, q)) => {
                asks.push(a);
                p = q;
            }
            None => break, // bad bytes: the rest is dropped (a real link would close)
        }
    }
}

/// Batches the kernel may run ahead of JavaScript before it waits.
const IN_FLIGHT: u64 = 16;

/// Way 5c: the link thread. It makes each step's asks ahead of the kernel,
/// four steps at most, and hears the answers as they come back. Returns the
/// feeder when the kernel's thread goes.
fn link_thread(
    mut f: Feeder,
    n: u32,
    sh: &Shared,
    asks: &SyncSender<Asks>,
    spent: &Receiver<Asks>,
    answers: &Receiver<Answers>,
) -> Feeder {
    let parse = sh.opts & O_PREPARSE != 0;
    loop {
        while let Ok(a) = answers.try_recv() {
            for (tag, seq, k) in a {
                answer(&mut f, tag, seq, k);
            }
        }
        let t = Instant::now();
        let (mut b, mut parts) = spent.try_recv().unwrap_or_default();
        b.clear();
        f.make(n, &mut b);
        if parse {
            parse_all(&b, &mut parts);
        }
        sh.add(C_LINK_MAKE, ns(t.elapsed()));
        // When the kernel has four steps of asks waiting, the link yields
        // and tries again for up to 200 us before it blocks in the channel:
        // a blocked sender must be woken by the kernel's receive, a system
        // call on the kernel's thread. Flat out a step is taken well within
        // that; paced (one step each 5.12 ms) the link blocks, and the wake
        // costs little.
        let mut x = (b, parts);
        let full = Instant::now();
        loop {
            if full.elapsed() > Duration::from_micros(200) {
                if asks.send(x).is_err() {
                    return drain(f, answers);
                }
                break;
            }
            match asks.try_send(x) {
                Ok(()) => break,
                Err(std::sync::mpsc::TrySendError::Full(y)) => {
                    x = y;
                    std::thread::yield_now();
                }
                Err(std::sync::mpsc::TrySendError::Disconnected(_)) => return drain(f, answers),
            }
        }
    }
}

/// The link's last answers, then its feeder back.
fn drain(mut f: Feeder, answers: &Receiver<Answers>) -> Feeder {
    while let Ok(a) = answers.try_recv() {
        for (tag, seq, k) in a {
            answer(&mut f, tag, seq, k);
        }
    }
    f
}

/// How the kernel thread wakes JavaScript after its steps.
#[derive(Debug, Clone, Copy, Default)]
pub struct WakeRule {
    /// Only when JavaScript has taken since the last wake (so a main thread
    /// that waits for its wake is not flooded).
    pub armed: bool,
    /// Above zero: a busy kernel (flat out) wakes at most once in this time,
    /// and an idle one (paced, between steps, or waiting for JavaScript to
    /// take) at once. Zero: after every step.
    pub coalesce: Duration,
}

/// The kernel thread. mode 0: flat out, waiting only when JavaScript is 16
/// batches behind. mode 1: one step every `period`, starting `phase` after
/// it starts. With `wake`, it wakes JavaScript after its steps in either
/// mode, by `rule`.
#[allow(clippy::too_many_arguments)]
pub fn run(
    mut k: Kernel,
    sh: Arc<Shared>,
    mode: u64,
    n: u32,
    period: Duration,
    phase: Duration,
    max: u64,
    wake: Option<Waker>,
    rule: WakeRule,
) -> Kernel {
    // Way 5c: the stand-in network on a thread of its own.
    let mut link_handle = None;
    if k.opts & O_LINK != 0 {
        let (atx, arx) = sync_channel::<Asks>(4);
        let (stx, srx) = channel::<Asks>();
        let (wtx, wrx) = channel::<Answers>();
        let f = std::mem::replace(&mut k.feeder, Feeder::new(1, 0, 0));
        let sh2 = sh.clone();
        link_handle = std::thread::Builder::new()
            .name("fero-link".into())
            .spawn(move || link_thread(f, n, &sh2, &atx, &srx, &wrx))
            .ok();
        k.link = Some(Link { asks: arx, spent: stx, answers: wtx });
    }
    let t0 = Instant::now() + phase;
    let mut steps = 0u64;
    // A step whose output JavaScript has not been woken for.
    let mut owed = false;
    let mut last_wake = Instant::now();
    // A wake only when JavaScript has taken since the last: it sets `armed`
    // before it reads, so a step it did not see always finds `armed` set
    // (both sides fence). When `armed` is not set, JavaScript has not taken
    // since the last wake, and that wake's work will take this step too.
    let try_wake = |owed: &mut bool, last: &mut Instant| {
        if let Some(w) = &wake {
            fence(Ordering::SeqCst);
            if !rule.armed || sh.armed.swap(false, Ordering::SeqCst) {
                (w.0)();
                sh.add(C_WAKES, 1);
                *last = Instant::now();
            }
        }
        *owed = false;
    };
    while !sh.stop.load(Ordering::Relaxed) && (max == 0 || steps < max) {
        if mode == 1 {
            let due = t0 + period * u32::try_from(steps).unwrap_or(u32::MAX);
            let now = Instant::now();
            if now < due {
                let left = due - now;
                if left > Duration::from_micros(300) {
                    std::thread::sleep(left - Duration::from_micros(200));
                }
                while Instant::now() < due {
                    std::hint::spin_loop();
                }
            } else {
                let late = ns(now - due);
                sh.c[C_LATE_MAX].fetch_max(late, Ordering::Relaxed);
            }
        } else {
            let w = Instant::now();
            let mut waited = false;
            while sh.committed.load(Ordering::Acquire).saturating_sub(sh.taken.load(Ordering::Acquire)) > IN_FLIGHT
                || k.steps_sent.saturating_sub(sh.steps_out.load(Ordering::Acquire)) > IN_FLIGHT
            {
                if sh.stop.load(Ordering::Relaxed) {
                    break;
                }
                if owed {
                    // Idle, waiting for JavaScript: a step it was not woken for is owed now.
                    try_wake(&mut owed, &mut last_wake);
                }
                waited = true;
                std::thread::yield_now();
            }
            if waited {
                sh.add(C_WAIT, ns(w.elapsed()));
            }
            if sh.stop.load(Ordering::Relaxed) {
                break;
            }
        }
        k.step(&sh, n);
        steps += 1;
        if wake.is_some() {
            owed = true;
            // Paced, the kernel is idle until its next step: wake at once.
            if mode == 1 || rule.coalesce.is_zero() || last_wake.elapsed() >= rule.coalesce {
                try_wake(&mut owed, &mut last_wake);
            }
        }
    }
    // The last steps may not have woken JavaScript: one wake more.
    if rule.armed || owed {
        if let Some(w) = &wake {
            (w.0)();
            sh.add(C_WAKES, 1);
        }
    }
    sh.add(C_WALL, ns(t0.elapsed()));
    if let Some(l) = k.link.take() {
        drop(l);
        if let Some(h) = link_handle {
            if let Ok(f) = h.join() {
                k.feeder = f;
            }
        }
    }
    k
}
