//! The kernel's step and its threads, for one group, without Node.
//!
//! Moved here from probes/p4-rust-judge/src/lib.rs, so a native bench can
//! run it with no Node; the boundary with Node stays in lib.rs. Each way this
//! probe tries is an option bit, set at setup; with every bit clear the step
//! is the baseline's, but for the planted mistake's second table of
//! versions, kept only when asked (`O_TABLE` keeps it always, as the
//! baseline did).

use crate::judge::{self, Ask, Feeder, Judge, Verdicts, ASK_CALL, ASK_REFUSED, ASK_WRITE, NO_ROW, PLANT_APPLIED};
use crate::kernel::{Batcher, Commit, Op};
use crate::rows::Rows;
use crate::store::{Span, Store};
use crate::store2::Store2;
use crate::value::{put_text, put_varint};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{channel, sync_channel, Receiver, Sender, SyncSender};
use std::sync::{Arc, Mutex, MutexGuard, RwLock, RwLockReadGuard, RwLockWriteGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The apply on a second thread (the baseline page's first way not asked).
pub const O_TWO: u32 = 1;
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
/// Way 5e (with way 2): prefetch instructions instead of touching.
pub const O_PREFETCH: u32 = 512;
/// Way 5f (with way 5c): the link thread also reads the asks, so the
/// kernel gets each ask's parts and does not parse it.
pub const O_PREPARSE: u32 = 1024;

/// One step's asks from the link thread: their bytes, and their parts when
/// the link read them (way 5f).
type Asks = (Vec<u8>, Vec<Ask>);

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
pub const C_APPLY2: usize = 22;
/// Way 5c: time the kernel waited for the link thread's asks.
pub const C_LINK_WAIT: usize = 23;
/// Way 5c: time the link thread spent making asks.
pub const C_LINK_MAKE: usize = 24;
/// The second thread's time waiting for the store's lock.
pub const C_APPLY2_LOCK: usize = 25;
/// Parts of judging the network's writes: reading the asks, and finding
/// their rows (the rest is the test and the record).
pub const C_PARSE: usize = 26;
pub const C_LOOKUP: usize = 27;
pub const NC: usize = 28;

/// The calls, for JavaScript to take.
#[derive(Debug, Default)]
pub struct OutQ {
    pub calls: Vec<u8>,
    pub ncalls: u64,
}

/// State the kernel's threads and the JavaScript thread share.
#[derive(Debug)]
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
    /// With a second thread, it wakes JavaScript once it has applied a step;
    /// held under the lock while it calls, so `stop` can take it away first.
    pub wake2: Mutex<Option<Waker>>,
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
            wake2: Mutex::new(None),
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

/// What the second thread applies: one step's batches, ops (way 1) and calls.
type Applied = (Vec<Vec<u8>>, Vec<Op>, Vec<u8>, u64);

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
    calls: Vec<u8>,
    ncalls: u64,
    batches: Vec<Vec<u8>>,
    spans: Vec<Span>,
    apply_tx: Option<Sender<Applied>>,
    /// Steps made; the thread that applies counts those it applied in `steps_out`.
    pub steps_sent: u64,
    call_spans: Vec<(usize, usize, u32)>,
    call_parts: Vec<u8>,
    /// Way 5c, while the kernel's thread runs: the link thread's asks.
    link: Option<Link>,
    logend_in_store: bool,
}

/// Way 5c: the channels to the link thread.
#[derive(Debug)]
struct Link {
    asks: Receiver<Asks>,
    spent: Sender<Asks>,
    answers: Sender<Vec<(u64, u64, bool)>>,
}

/// The second thread: applies each step's batches, then lets its calls up,
/// as the kernel thread does when alone.
fn apply_thread(sh: &Shared, rx: &Receiver<Applied>) {
    let mut spans = Vec::new();
    while let Ok((batches, ops, calls, ncalls)) = rx.recv() {
        let t = Instant::now();
        if sh.opts & O_INPLACE != 0 {
            sh.apply_ops_chunked(&batches, &ops);
        } else {
            for b in &batches {
                sh.apply_chunked(b, &mut spans);
            }
        }
        {
            let mut q = lock(&sh.out);
            q.calls.extend_from_slice(&calls);
            q.ncalls += ncalls;
            sh.steps_out.fetch_add(1, Ordering::Release);
        }
        sh.committed.fetch_add(batches.len() as u64, Ordering::Release);
        sh.add(C_APPLY2, ns(t.elapsed()));
        if let Some(w) = lock(&sh.wake2).as_ref() {
            (w.0)();
        }
    }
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
        st.logend_here = opts & O_TWO == 0;
        st.warm_mode = if opts & O_PREFETCH != 0 {
            2
        } else if opts & O_WARM2 != 0 {
            1
        } else {
            0
        };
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

impl Kernel {
    /// A kernel over `rows` rows (and the store `sh` holds, made by
    /// `make_store` with the same options).
    pub fn new(sh: &Arc<Shared>, rows: u32, permille: u32, stale: u64, opts: u32) -> Self {
        let in_store = sh.read().holds_logend();
        let mut k = Kernel {
            opts,
            judge: Judge::new(rows as usize, !in_store, opts & O_TABLE != 0),
            feeder: Feeder::new(rows, permille, stale),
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
            calls: Vec::new(),
            ncalls: 0,
            batches: Vec::new(),
            spans: Vec::new(),
            apply_tx: None,
            steps_sent: 0,
            call_spans: Vec::new(),
            call_parts: Vec::new(),
            link: None,
            logend_in_store: in_store,
        };
        if opts & O_TWO != 0 {
            let (tx, rx) = channel::<Applied>();
            let sh = sh.clone();
            let _ = std::thread::Builder::new().name("fero-apply".into()).spawn(move || apply_thread(&sh, &rx));
            k.apply_tx = Some(tx);
        }
        k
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
        let st = if self.logend_in_store {
            Some(st)
        } else {
            drop(st);
            None
        };
        let in_place = self.opts & O_INPLACE != 0;
        let now = if in_place { now_ms() } else { 0 };
        for j in 0..self.asks.len() {
            let a = self.asks[j];
            let row = self.rows[j];
            match a.kind {
                ASK_WRITE => {
                    let r = row as usize;
                    let cur = if row == NO_ROW {
                        0
                    } else if self.judge.plant == PLANT_APPLIED {
                        self.judge.applied[r]
                    } else if let Some(st) = &st {
                        st.logend(row)
                    } else {
                        self.judge.versions[r]
                    };
                    let Some((seq, stream)) = self.judge.decide(src, &a, row, cur, from_js, &mut self.v) else {
                        continue;
                    };
                    match &st {
                        Some(st) => st.set_logend(row, seq),
                        None => self.judge.versions[r] = seq,
                    }
                    if in_place {
                        self.ops.push(Judge::encode_in_place(src, &a, row, seq, stream, now, &mut self.batcher));
                    } else {
                        self.judge.encode(src, &a, seq, stream, &mut self.rec);
                    }
                }
                ASK_REFUSED => {
                    self.v.answers.push((a.tag, judge::REFUSED));
                    sh.add(C_JS_REFUSED, 1);
                }
                ASK_CALL => {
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
    }

    /// One step: JavaScript's writes, then `n` writes from the network,
    /// judged, committed and applied.
    pub fn step(&mut self, sh: &Shared, n: u32) -> u32 {
        let ta = Instant::now();
        self.rec.clear();
        self.v.clear();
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
        let js_answers = self.v.answers.len();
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
        if self.opts & O_TWO != 0 {
            if let Some(tx) = &self.apply_tx {
                // The baseline's way copied the batches; way 1 moves them.
                let (sent, ops) = if self.opts & O_INPLACE != 0 {
                    (std::mem::take(&mut batches), std::mem::take(&mut self.ops))
                } else {
                    (batches.clone(), Vec::new())
                };
                let _ = tx.send((sent, ops, std::mem::take(&mut self.calls), self.ncalls));
            }
        } else {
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
            sh.committed.fetch_add(batches.len() as u64, Ordering::Release);
        }
        if !self.judge.applied.is_empty() {
            for (&r, &s) in self.v.ids.iter().zip(self.v.seqs.iter()) {
                self.judge.applied[r as usize] = s;
            }
        }
        let tf = Instant::now();
        match &self.link {
            Some(l) => {
                let _ = l.answers.send(
                    self.v.answers.iter().enumerate().map(|(j, &(tag, seq))| (tag, seq, j < js_answers)).collect(),
                );
            }
            None => {
                for (j, &(tag, seq)) in self.v.answers.iter().enumerate() {
                    self.feeder.answer(tag, seq, j < js_answers);
                }
            }
        }
        let tg = Instant::now();
        if self.opts & O_INPLACE != 0 && self.opts & O_TWO == 0 {
            // The spent batches keep their memory for the next steps.
            self.batcher.pool.append(&mut batches);
        }
        self.batches = batches;
        self.steps_sent += 1;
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
    answers: &Receiver<Vec<(u64, u64, bool)>>,
) -> Feeder {
    let parse = sh.opts & O_PREPARSE != 0;
    loop {
        while let Ok(a) = answers.try_recv() {
            for (tag, seq, js) in a {
                f.answer(tag, seq, js);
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
fn drain(mut f: Feeder, answers: &Receiver<Vec<(u64, u64, bool)>>) -> Feeder {
    while let Ok(a) = answers.try_recv() {
        for (tag, seq, js) in a {
            f.answer(tag, seq, js);
        }
    }
    f
}

/// The kernel thread. mode 0: flat out, waiting only when JavaScript is 16
/// batches behind. mode 1: one step every `period`, starting `phase` after
/// it starts, waking JavaScript after each.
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
) -> Kernel {
    // Way 5c: the stand-in network on a thread of its own.
    let mut link_handle = None;
    if k.opts & O_LINK != 0 {
        let (atx, arx) = sync_channel::<Asks>(4);
        let (stx, srx) = channel::<Asks>();
        let (wtx, wrx) = channel::<Vec<(u64, u64, bool)>>();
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
        if let Some(w) = &wake {
            (w.0)();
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
