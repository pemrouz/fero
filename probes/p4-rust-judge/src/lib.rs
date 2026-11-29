//! Probe P4-rust-judge: the leader's built-in check judged in Rust.
//!
//! Writes arrive in Rust: a thread of the addon stands for the kernel. Each
//! step it takes the writes JavaScript made for method calls (if any), makes
//! the network's writes (the feeder), judges every write's `version` guard
//! on the log-end state, commits the records at once (P4's stand-in: no disk,
//! no network, no Raft) and then, by form:
//! - A-R (form 0): hands JavaScript the committed batches, with each
//!   record's row id beside it; JavaScript decodes and folds them into
//!   `data`'s rows, which stay JavaScript objects, found by id.
//! - B-R (form 1): applies them to the rows it holds as bytes and leaves
//!   notices; JavaScript tells `data` which rows changed.
//!
//! Method calls go up to JavaScript as they are; the writes JavaScript makes
//! for them come back down through `handIn` and are judged at the next step,
//! in the same one order as every other write. Refusals never go up.
//!
//! No outside crates. `unsafe` is only what Node's C interface needs. Each
//! use says why it is sound.

pub mod judge;
pub mod kernel;
pub mod store;
pub mod value;

#[cfg(not(test))]
mod node {
    //! The boundary with Node: its C interface (N-API), declared by hand, as
    //! P4's.

    use crate::judge::{self, Ask, Feeder, Index, Judge, Verdicts, ASK_CALL, ASK_REFUSED, ASK_WRITE, NO_ROW};
    use crate::kernel::{self, Commit};
    use crate::store::{Span, Store};
    use crate::value::{put_text, put_varint};
    use std::cell::RefCell;
    use std::ffi::{c_char, c_void};
    use std::ptr;
    use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
    use std::sync::mpsc::{channel, Sender};
    use std::sync::{Arc, Mutex, MutexGuard, RwLock, RwLockReadGuard, RwLockWriteGuard};
    use std::thread::JoinHandle;
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

    #[allow(non_camel_case_types)]
    type napi_env = *mut c_void;
    #[allow(non_camel_case_types)]
    type napi_value = *mut c_void;
    #[allow(non_camel_case_types)]
    type napi_callback_info = *mut c_void;
    #[allow(non_camel_case_types)]
    type napi_status = i32;
    #[allow(non_camel_case_types)]
    type napi_callback = Option<unsafe extern "C" fn(napi_env, napi_callback_info) -> napi_value>;
    #[allow(non_camel_case_types)]
    type napi_threadsafe_function = *mut c_void;
    #[allow(non_camel_case_types)]
    type napi_finalize = Option<unsafe extern "C" fn(napi_env, *mut c_void, *mut c_void)>;
    #[allow(non_camel_case_types)]
    type napi_tsfn_call_js = Option<unsafe extern "C" fn(napi_env, napi_value, *mut c_void, *mut c_void)>;

    const NAPI_OK: napi_status = 0;
    const UINT8_ARRAY: i32 = 1;
    const UINT32_ARRAY: i32 = 6;
    const FLOAT64_ARRAY: i32 = 8;
    const TSFN_NONBLOCKING: i32 = 0;
    const TSFN_RELEASE: i32 = 0;

    extern "C" {
        fn napi_create_function(
            env: napi_env,
            name: *const c_char,
            length: usize,
            cb: napi_callback,
            data: *mut c_void,
            result: *mut napi_value,
        ) -> napi_status;
        fn napi_set_named_property(
            env: napi_env,
            object: napi_value,
            name: *const c_char,
            value: napi_value,
        ) -> napi_status;
        fn napi_get_cb_info(
            env: napi_env,
            info: napi_callback_info,
            argc: *mut usize,
            argv: *mut napi_value,
            this: *mut napi_value,
            data: *mut *mut c_void,
        ) -> napi_status;
        fn napi_get_typedarray_info(
            env: napi_env,
            value: napi_value,
            kind: *mut i32,
            length: *mut usize,
            data: *mut *mut c_void,
            buffer: *mut napi_value,
            offset: *mut usize,
        ) -> napi_status;
        fn napi_get_value_double(env: napi_env, value: napi_value, result: *mut f64) -> napi_status;
        fn napi_create_double(env: napi_env, value: f64, result: *mut napi_value) -> napi_status;
        fn napi_create_string_utf8(
            env: napi_env,
            s: *const c_char,
            length: usize,
            result: *mut napi_value,
        ) -> napi_status;
        fn napi_throw_error(env: napi_env, code: *const c_char, msg: *const c_char) -> napi_status;
        fn napi_create_threadsafe_function(
            env: napi_env,
            func: napi_value,
            async_resource: napi_value,
            async_resource_name: napi_value,
            max_queue_size: usize,
            initial_thread_count: usize,
            thread_finalize_data: *mut c_void,
            thread_finalize_cb: napi_finalize,
            context: *mut c_void,
            call_js_cb: napi_tsfn_call_js,
            result: *mut napi_threadsafe_function,
        ) -> napi_status;
        fn napi_call_threadsafe_function(func: napi_threadsafe_function, data: *mut c_void, mode: i32) -> napi_status;
        fn napi_release_threadsafe_function(func: napi_threadsafe_function, mode: i32) -> napi_status;
    }

    /// A function on the JavaScript thread that the kernel thread wakes once
    /// per step (BUILD 2.2: native threads wake JavaScript once per round).
    #[derive(Debug, Clone, Copy)]
    struct Wake(napi_threadsafe_function);

    // SAFETY: Node's documentation says napi_call_threadsafe_function may be
    // called from any thread; the handle is only a pointer Node gave us, and
    // it is released on the JavaScript thread only after the kernel thread
    // that calls it has been joined.
    #[allow(unsafe_code)]
    unsafe impl Send for Wake {}

    impl Wake {
        #[allow(unsafe_code)] // a call into Node; the block says why it is sound
        fn call(self) {
            // SAFETY: the handle is live until `stop` releases it, which joins
            // this thread first; a null data pointer is allowed with no
            // call_js callback, and Node then calls the function with no
            // arguments.
            unsafe { napi_call_threadsafe_function(self.0, ptr::null_mut(), TSFN_NONBLOCKING) };
        }
    }

    /// Counters both threads write, read by `stats`.
    const C_STEPS: usize = 0;
    const C_BUSY: usize = 1;
    const C_JS_JUDGE: usize = 2;
    const C_MAKE: usize = 3;
    const C_JUDGE: usize = 4;
    const C_COMMIT: usize = 5;
    const C_OUT: usize = 6;
    const C_ANSWER: usize = 7;
    const C_RECORDS: usize = 8;
    const C_NET_OK: usize = 9;
    const C_NET_NO: usize = 10;
    const C_JS_OK: usize = 11;
    const C_JS_NO: usize = 12;
    const C_JS_REFUSED: usize = 13;
    const C_CALLS: usize = 14;
    const C_LATE_MAX: usize = 15;
    const C_WAIT: usize = 16;
    const C_BATCHES: usize = 17;
    const C_TAKES: usize = 18;
    const C_HANDINS: usize = 19;
    const C_GETS: usize = 20;
    const C_WALL: usize = 21;
    const C_APPLY2: usize = 22;
    const NC: usize = 23;

    /// What JavaScript takes in form A-R, and the calls in both forms.
    #[derive(Debug, Default)]
    struct OutQ {
        items: Vec<u8>,
        ids: Vec<u32>,
        batches: u64,
        calls: Vec<u8>,
        ncalls: u64,
    }

    /// State both threads share.
    #[derive(Debug)]
    struct Shared {
        form: u32,
        store: RwLock<Store>,
        out: Mutex<OutQ>,
        inbox: Mutex<Vec<u8>>,
        readers: AtomicU32,
        committed: AtomicU64,
        /// Steps whose output is out (handed up or applied), and those JavaScript took.
        steps_out: AtomicU64,
        steps_taken: AtomicU64,
        taken: AtomicU64,
        stop: AtomicBool,
        /// With a second thread (not asked), it wakes JavaScript once it has
        /// applied a step; held under the lock while it calls, so `stop` can
        /// take it away before releasing it.
        wake2: Mutex<Option<Wake>>,
        c: [AtomicU64; NC],
    }

    fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
        m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    impl Shared {
        fn add(&self, i: usize, v: u64) {
            self.c[i].fetch_add(v, Ordering::Relaxed);
        }
        fn read(&self) -> RwLockReadGuard<'_, Store> {
            self.readers.fetch_add(1, Ordering::Relaxed);
            let g = self.store.read().unwrap_or_else(std::sync::PoisonError::into_inner);
            self.readers.fetch_sub(1, Ordering::Relaxed);
            g
        }
        fn write(&self) -> RwLockWriteGuard<'_, Store> {
            self.store.write().unwrap_or_else(std::sync::PoisonError::into_inner)
        }
        /// The store for `take`, if no one holds it and no batch is part
        /// applied: `take` tells nothing rather than wait (as P4-bytes).
        fn try_whole(&self) -> Option<RwLockWriteGuard<'_, Store>> {
            let st = match self.store.try_write() {
                Ok(st) => st,
                Err(std::sync::TryLockError::Poisoned(e)) => e.into_inner(),
                Err(std::sync::TryLockError::WouldBlock) => return None,
            };
            (!st.in_batch()).then_some(st)
        }
        /// Applies one committed batch in chunks of 8 records, letting the
        /// main thread's reads in between (as P4-bytes's apply thread).
        fn apply_chunked(&self, b: &[u8], spans: &mut Vec<Span>) {
            if Store::spans(b, spans).is_err() {
                self.write().refused += 1;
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
    }

    fn ns(d: Duration) -> u64 {
        u64::try_from(d.as_nanos()).unwrap_or(u64::MAX)
    }

    fn now_ms() -> u64 {
        SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
    }

    /// The kernel's own state: owned by its thread while it runs, else by
    /// the JavaScript thread (the check's steps run inline).
    #[derive(Debug)]
    struct Kernel {
        form: u32,
        judge: Judge,
        index: Option<Index>,
        feeder: Feeder,
        commit: Commit,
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
        /// Not asked, B-R only: bit 0, the apply runs on a second thread;
        /// bit 1, each call brings its row up (bytes and version, as applied).
        opts: u32,
        /// The second thread's queue (bit 0).
        apply_tx: Option<Sender<Applied>>,
        /// Steps made; the second thread counts those it applied in `steps_out`.
        steps_sent: u64,
        /// Bit 1: each call's bytes so far, and its row's slot.
        call_spans: Vec<(usize, usize, u32)>,
        call_parts: Vec<u8>,
    }

    /// What the second thread applies: one step's batches and its calls.
    type Applied = (Vec<Vec<u8>>, Vec<u8>, u64);

    /// The second thread (not asked): applies each step's batches, then lets
    /// its calls up, as the kernel thread does in form B-R.
    fn apply_thread(sh: &Shared, rx: &std::sync::mpsc::Receiver<Applied>) {
        let mut spans = Vec::new();
        while let Ok((batches, calls, ncalls)) = rx.recv() {
            let t = Instant::now();
            for b in &batches {
                sh.apply_chunked(b, &mut spans);
            }
            {
                let mut q = lock(&sh.out);
                q.calls.extend_from_slice(&calls);
                q.ncalls += ncalls;
                sh.steps_out.fetch_add(1, Ordering::Release);
            }
            sh.committed.fetch_add(batches.len() as u64, Ordering::Release);
            sh.add(C_APPLY2, ns(t.elapsed()));
            if let Some(w) = *lock(&sh.wake2) {
                w.call();
            }
        }
    }

    impl Kernel {
        /// Looks up the rows of `self.asks` whose keys are in `src`.
        fn lookup(&mut self, sh: &Shared, src: &[u8]) {
            self.keys.clear();
            for a in &self.asks {
                self.keys.push(if a.kind == ASK_REFUSED { (0, 0) } else { a.key });
            }
            if self.form == 0 {
                if let Some(ix) = &self.index {
                    ix.find_all(src, &self.keys, &mut self.hs, &mut self.rows);
                }
            } else {
                sh.read().find_all(src, &self.keys, &mut self.hs, &mut self.rows);
            }
        }

        /// Judges every ask in `src`: writes are judged, calls go up,
        /// JavaScript's refusals are answered.
        fn judge_all(&mut self, sh: &Shared, src: &[u8], from_js: bool) {
            self.asks.clear();
            let mut p = 0;
            while p < src.len() {
                match judge::parse(src, p) {
                    Some((a, q)) => {
                        self.asks.push(a);
                        p = q;
                    }
                    None => break, // bad bytes: the rest is dropped (a real link would close)
                }
            }
            self.lookup(sh, src);
            for j in 0..self.asks.len() {
                let a = self.asks[j];
                let row = self.rows[j];
                match a.kind {
                    ASK_WRITE => self.judge.judge(src, &a, row, from_js, &mut self.rec, &mut self.v),
                    ASK_REFUSED => {
                        self.v.answers.push((a.tag, judge::REFUSED));
                        sh.add(C_JS_REFUSED, 1);
                    }
                    ASK_CALL => {
                        // Up to JavaScript as it is: tag, call id, key, row id, guard, argument.
                        let start = self.calls.len();
                        let c = &mut self.calls;
                        put_varint(c, a.tag);
                        put_varint(c, a.call);
                        put_text(c, &src[a.key.0..a.key.1]);
                        put_varint(c, if row == NO_ROW { 0 } else { u64::from(row) });
                        put_varint(c, a.guard);
                        put_varint(c, a.arg);
                        self.ncalls += 1;
                        if self.opts & 2 != 0 {
                            self.call_spans.push((start, self.calls.len(), row));
                        }
                    }
                    _ => {}
                }
            }
        }

        /// One step: JavaScript's writes, then `n` writes from the network,
        /// judged, committed, and handed up (A-R) or applied (B-R).
        fn step(&mut self, sh: &Shared, n: u32) -> u32 {
            let ta = Instant::now();
            self.rec.clear();
            self.v.clear();
            self.calls.clear();
            self.ncalls = 0;
            self.call_spans.clear();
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
            self.arrive.clear();
            self.feeder.make(n, &mut self.arrive);
            let tc = Instant::now();
            let arrive = std::mem::take(&mut self.arrive);
            self.judge_all(sh, &arrive, false);
            self.arrive = arrive;
            let td = Instant::now();
            let count = self.v.records;
            let mut batches = std::mem::take(&mut self.batches);
            batches.clear();
            if count > 0 && self.commit.hand_in(&self.rec, count, now_ms(), |b| batches.push(b)).is_err() {
                batches.clear(); // cannot happen: the judge wrote whole records
            }
            let te = Instant::now();
            if self.form == 0 {
                // A-R: hand the committed batches up, each record's row id beside it.
                let mut q = lock(&sh.out);
                for b in &batches {
                    kernel::item(b, &mut q.items);
                }
                q.ids.extend_from_slice(&self.v.ids);
                q.batches += batches.len() as u64;
                q.calls.extend_from_slice(&self.calls);
                q.ncalls += self.ncalls;
                sh.steps_out.fetch_add(1, Ordering::Release);
                drop(q);
                sh.committed.fetch_add(batches.len() as u64, Ordering::Release);
            } else if self.opts & 1 != 0 {
                // Not asked: the second thread applies them and lets the calls up.
                if let Some(tx) = &self.apply_tx {
                    let _ = tx.send((batches.clone(), std::mem::take(&mut self.calls), self.ncalls));
                }
            } else {
                // B-R: apply them to the rows held as bytes; the notices wait for take.
                let mut spans = std::mem::take(&mut self.spans);
                for b in &batches {
                    sh.apply_chunked(b, &mut spans);
                }
                self.spans = spans;
                if self.opts & 2 != 0 && !self.call_spans.is_empty() {
                    // Not asked: each call brings its row up, as applied now,
                    // which is what data holds once it is told of this step.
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
            for (&r, &s) in self.v.ids.iter().zip(self.v.seqs.iter()) {
                self.judge.applied[r as usize] = s;
            }
            let tf = Instant::now();
            for (j, &(tag, seq)) in self.v.answers.iter().enumerate() {
                self.feeder.answer(tag, seq, j < js_answers);
            }
            let tg = Instant::now();
            self.batches = batches;
            self.steps_sent += 1;
            let after = self.judge.counts;
            sh.add(C_STEPS, 1);
            sh.add(C_JS_JUDGE, ns(tb - ta));
            sh.add(C_MAKE, ns(tc - tb));
            sh.add(C_JUDGE, ns(td - tc));
            sh.add(C_COMMIT, ns(te - td));
            sh.add(C_OUT, ns(tf - te));
            sh.add(C_ANSWER, ns(tg - tf));
            sh.add(C_BUSY, ns(tg - ta));
            sh.add(C_RECORDS, u64::from(count));
            sh.add(C_NET_OK, after[0] - before[0]);
            sh.add(C_NET_NO, after[1] - before[1]);
            sh.add(C_JS_OK, after[2] - before[2]);
            sh.add(C_JS_NO, after[3] - before[3]);
            sh.add(C_CALLS, self.ncalls);
            sh.add(C_BATCHES, self.batches.len() as u64);
            count
        }
    }

    /// The JavaScript thread's state.
    #[derive(Debug, Default)]
    struct Global {
        shared: Option<Arc<Shared>>,
        kernel: Option<Kernel>,
        thread: Option<JoinHandle<Kernel>>,
        wake: Option<Wake>,
    }

    thread_local! {
        static G: RefCell<Global> = RefCell::new(Global::default());
    }

    /// Batches the kernel may run ahead of JavaScript before it waits.
    const IN_FLIGHT: u64 = 16;

    /// The kernel thread. mode 0: flat out, waiting only when JavaScript is
    /// 16 batches behind. mode 1: one step every `period`, waking JavaScript
    /// after each.
    fn run(
        mut k: Kernel,
        sh: Arc<Shared>,
        mode: u64,
        n: u32,
        period: Duration,
        max: u64,
        wake: Option<Wake>,
    ) -> Kernel {
        let t0 = Instant::now();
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
                // Saturating: with a second thread, a take can count a batch
                // before the thread that applied it does.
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
            if let Some(w) = wake {
                w.call();
            }
        }
        sh.add(C_WALL, ns(t0.elapsed()));
        k
    }

    // ── helpers for the calls ──────────────────────────────────────────────

    #[allow(unsafe_code)] // a call into Node; the block says why it is sound
    fn throw(env: napi_env, msg: &'static [u8]) -> napi_value {
        // SAFETY: `msg` ends in a zero byte (every message here is a literal
        // that does), and a null code is allowed.
        unsafe { napi_throw_error(env, ptr::null(), msg.as_ptr().cast()) };
        ptr::null_mut()
    }

    #[allow(unsafe_code)] // a call into Node; the block says why it is sound
    fn num(env: napi_env, v: f64) -> napi_value {
        let mut out = ptr::null_mut();
        // SAFETY: `out` is a local Node writes one value into.
        let st = unsafe { napi_create_double(env, v, &mut out) };
        if st != NAPI_OK {
            return throw(env, b"p4-rust-judge: could not make a number\0");
        }
        out
    }

    #[allow(clippy::cast_precision_loss)]
    fn f(v: u64) -> f64 {
        v as f64
    }

    /// The call's arguments, up to six.
    #[allow(unsafe_code)] // a call into Node; the block says why it is sound
    fn args(env: napi_env, info: napi_callback_info) -> ([napi_value; 6], usize) {
        let mut argv = [ptr::null_mut(); 6];
        let mut argc = argv.len();
        // SAFETY: `info` is the one Node passed to this callback; `argv` has
        // room for `argc` values, and Node writes at most that many.
        let st = unsafe { napi_get_cb_info(env, info, &mut argc, argv.as_mut_ptr(), ptr::null_mut(), ptr::null_mut()) };
        if st != NAPI_OK {
            return (argv, 0);
        }
        (argv, argc)
    }

    /// A whole number from 0 to 2^53 given as a JavaScript number.
    #[allow(unsafe_code)] // a call into Node; the block says why it is sound
    fn whole(env: napi_env, v: napi_value) -> Option<u64> {
        let mut out = 0f64;
        // SAFETY: `out` is a local; Node checks that `v` is a number.
        let st = unsafe { napi_get_value_double(env, v, &mut out) };
        if st != NAPI_OK || !(0.0..=9_007_199_254_740_992.0).contains(&out) || out.fract() != 0.0 {
            return None;
        }
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        Some(out as u64)
    }

    /// A typed array's memory: where it starts and its length in bytes.
    #[allow(unsafe_code)] // a call into Node; the block says why it is sound
    fn typed(env: napi_env, v: napi_value, kind: i32, size: usize) -> Option<(*mut u8, usize)> {
        let mut k = -1;
        let mut len = 0usize;
        let mut data: *mut c_void = ptr::null_mut();
        // SAFETY: every out-pointer is a local; Node checks that `v` is a typed array.
        let st =
            unsafe { napi_get_typedarray_info(env, v, &mut k, &mut len, &mut data, ptr::null_mut(), ptr::null_mut()) };
        if st != NAPI_OK || k != kind {
            return None;
        }
        Some((data.cast::<u8>(), len.checked_mul(size)?))
    }

    /// Typed arrays' memory as slices, once none overlaps another.
    #[allow(unsafe_code)] // the slices are made here; the block says why it is sound
    fn slices<'a, const N: usize>(parts: [(*mut u8, usize); N]) -> Option<[&'a mut [u8]; N]> {
        for i in 0..N {
            for j in i + 1..N {
                let (a, al) = parts[i];
                let (b, bl) = parts[j];
                let (a0, b0) = (a as usize, b as usize);
                if al > 0 && bl > 0 && a0 < b0 + bl && b0 < a0 + al {
                    return None;
                }
            }
        }
        Some(parts.map(|(p, n)| {
            if n == 0 || p.is_null() {
                return &mut [][..];
            }
            // SAFETY: Node said `p` points at a typed array's first element
            // with `n` bytes after it. The arrays are arguments of the call
            // being served, so they stay alive and in place until it returns,
            // and every caller drops the slices before it returns (the
            // lifetime is never relied on past that). No JavaScript runs
            // during the call and no other thread is given these bytes. The
            // loop above refused any two that overlap, so no byte has two
            // mutable slices.
            unsafe { std::slice::from_raw_parts_mut(p, n) }
        }))
    }

    fn put_f64s(dst: &mut [u8], vals: &[f64]) {
        for (i, v) in vals.iter().enumerate() {
            if let Some(d) = dst.get_mut(i * 8..i * 8 + 8) {
                d.copy_from_slice(&v.to_le_bytes());
            }
        }
    }

    fn put_u32s(dst: &mut [u8], at: usize, vals: &[u32]) -> bool {
        let Some(d) = dst.get_mut(at * 4..(at + vals.len()) * 4) else { return false };
        for (c, v) in d.chunks_exact_mut(4).zip(vals.iter()) {
            c.copy_from_slice(&v.to_le_bytes());
        }
        true
    }

    fn shared() -> Option<Arc<Shared>> {
        G.with(|g| g.borrow().shared.clone())
    }

    // ── the calls ──────────────────────────────────────────────────────────

    /// `setup(rows, form, permille, stale, opts?)`: rows `u0` to `u{rows-1}`;
    /// form 0 (A-R: Rust keeps a table from key to id and the versions) or 1
    /// (B-R: Rust holds the rows as bytes); method calls in a thousand writes;
    /// one write in `stale` with an older version (0: none); opts, not asked,
    /// B-R only: bit 0 the apply on a second thread, bit 1 calls that bring
    /// their row up.
    extern "C" fn setup(env: napi_env, info: napi_callback_info) -> napi_value {
        let (argv, argc) = args(env, info);
        let vals: Vec<Option<u64>> = argv[..argc.min(5)].iter().map(|&v| whole(env, v)).collect();
        let opts = vals.get(4).copied().flatten().and_then(|o| u32::try_from(o).ok()).unwrap_or(0);
        let (Some(Some(rows)), Some(Some(form)), Some(Some(permille)), Some(Some(stale))) =
            (vals.first(), vals.get(1), vals.get(2), vals.get(3))
        else {
            return throw(env, b"p4-rust-judge: setup(rows, form, permille, stale, opts?)\0");
        };
        let (Ok(rows), Ok(form), Ok(permille)) = (u32::try_from(*rows), u32::try_from(*form), u32::try_from(*permille))
        else {
            return throw(env, b"p4-rust-judge: setup's numbers are too big\0");
        };
        if form > 1 || permille > 1000 {
            return throw(env, b"p4-rust-judge: form 0 or 1, permille up to 1000\0");
        }
        stop_thread();
        let mut st = Store::with_capacity(if form == 1 { rows as usize } else { 0 });
        if form == 1 {
            st.fill(rows);
            st.notify = true;
            st.shadowing = true;
        }
        let shared = Arc::new(Shared {
            form,
            store: RwLock::new(st),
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
        });
        let k = Kernel {
            form,
            judge: Judge::new(rows as usize),
            index: (form == 0).then(|| Index::fill(rows)),
            feeder: Feeder::new(rows, permille, *stale),
            commit: Commit::default(),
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
            opts: if form == 1 { opts } else { 0 },
            apply_tx: None,
            steps_sent: 0,
            call_spans: Vec::new(),
            call_parts: Vec::new(),
        };
        let mut k = k;
        if k.opts & 1 != 0 {
            let (tx, rx) = channel::<Applied>();
            let sh = shared.clone();
            std::thread::spawn(move || apply_thread(&sh, &rx));
            k.apply_tx = Some(tx);
        }
        G.with(|g| {
            let mut g = g.borrow_mut();
            *g = Global { shared: Some(shared), kernel: Some(k), ..Global::default() };
        });
        num(env, f(u64::from(rows)))
    }

    /// Stops the kernel thread, if one runs, and takes its state back.
    #[allow(unsafe_code)] // a call into Node; the block says why it is sound
    fn stop_thread() {
        G.with(|g| {
            let mut g = g.borrow_mut();
            if let Some(sh) = &g.shared {
                sh.stop.store(true, Ordering::Relaxed);
            }
            if let Some(h) = g.thread.take() {
                if let Ok(k) = h.join() {
                    g.kernel = Some(k);
                }
            }
            if let Some(sh) = &g.shared {
                // The second thread may still be applying; it calls the wake
                // only under this lock, so once it is empty it calls no more.
                *lock(&sh.wake2) = None;
            }
            if let Some(w) = g.wake.take() {
                // SAFETY: the only thread that called it has been joined above.
                unsafe { napi_release_threadsafe_function(w.0, TSFN_RELEASE) };
            }
            if let Some(sh) = &g.shared {
                sh.stop.store(false, Ordering::Relaxed);
            }
        });
    }

    /// `step(n)`: one kernel step on this thread (the check): JavaScript's
    /// writes, then `n` network writes. Returns the records committed.
    extern "C" fn step(env: napi_env, info: napi_callback_info) -> napi_value {
        let (argv, argc) = args(env, info);
        let Some(n) = (argc == 1).then(|| whole(env, argv[0])).flatten().and_then(|n| u32::try_from(n).ok()) else {
            return throw(env, b"p4-rust-judge: step(n)\0");
        };
        let got = G.with(|g| {
            let mut g = g.borrow_mut();
            let sh = g.shared.clone()?;
            let k = g.kernel.as_mut()?;
            let r = k.step(&sh, n);
            // With a second thread, the check's step ends once it has applied.
            while sh.steps_out.load(Ordering::Acquire) < k.steps_sent {
                std::thread::yield_now();
            }
            Some(r)
        });
        match got {
            Some(r) => num(env, f(u64::from(r))),
            None => throw(env, b"p4-rust-judge: step needs setup and no running thread\0"),
        }
    }

    /// `start(mode, n, writesPerSecond, maxSteps, wake?)`: the kernel thread.
    /// mode 0 flat out; mode 1 paced, one step of `n` writes every
    /// n / writesPerSecond s, calling `wake` (a function) after each step.
    #[allow(unsafe_code)] // calls into Node; each block says why it is sound
    extern "C" fn start(env: napi_env, info: napi_callback_info) -> napi_value {
        let (argv, argc) = args(env, info);
        if argc < 4 {
            return throw(env, b"p4-rust-judge: start(mode, n, writesPerSecond, maxSteps, wake?)\0");
        }
        let (Some(mode), Some(n), Some(wps), Some(max)) =
            (whole(env, argv[0]), whole(env, argv[1]), whole(env, argv[2]), whole(env, argv[3]))
        else {
            return throw(env, b"p4-rust-judge: start's numbers\0");
        };
        let Ok(n) = u32::try_from(n) else { return throw(env, b"p4-rust-judge: n\0") };
        if mode > 1 || wps == 0 {
            return throw(env, b"p4-rust-judge: mode 0 or 1, writesPerSecond > 0\0");
        }
        let mut wake = None;
        if argc >= 5 {
            let mut name = ptr::null_mut();
            let label = b"p4-rust-judge-wake";
            // SAFETY: `label` is valid for its length; `name` is a local.
            let st = unsafe { napi_create_string_utf8(env, label.as_ptr().cast(), label.len(), &mut name) };
            if st != NAPI_OK {
                return throw(env, b"p4-rust-judge: could not name the wake\0");
            }
            let mut t = ptr::null_mut();
            // SAFETY: `argv[4]` is the call's argument (Node checks it is a
            // function); the name is a string made above; no finalizer, no
            // context and no call_js callback, so Node calls the function with
            // no arguments; `t` is a local.
            let st = unsafe {
                napi_create_threadsafe_function(
                    env,
                    argv[4],
                    ptr::null_mut(),
                    name,
                    0,
                    1,
                    ptr::null_mut(),
                    None,
                    ptr::null_mut(),
                    None,
                    &mut t,
                )
            };
            if st != NAPI_OK {
                return throw(env, b"p4-rust-judge: start's wake must be a function\0");
            }
            wake = Some(Wake(t));
        }
        let ok = G.with(|g| {
            let mut g = g.borrow_mut();
            if g.thread.is_some() {
                return false;
            }
            let (Some(sh), Some(k)) = (g.shared.clone(), g.kernel.take()) else { return false };
            let period = Duration::from_nanos(u64::from(n) * 1_000_000_000 / wps);
            // With a second thread, it wakes JavaScript once a step is applied.
            let wake_k = if k.opts & 1 != 0 {
                *lock(&sh.wake2) = wake;
                None
            } else {
                wake
            };
            g.thread = Some(std::thread::spawn(move || run(k, sh, mode, n, period, max, wake_k)));
            g.wake = wake;
            true
        });
        if !ok {
            return throw(env, b"p4-rust-judge: start needs setup and no running thread\0");
        }
        num(env, 0.0)
    }

    /// `stop()`: stops the kernel thread and takes its state back.
    extern "C" fn stop(env: napi_env, _info: napi_callback_info) -> napi_value {
        stop_thread();
        num(env, 0.0)
    }

    /// `running()`: 1 while the kernel thread has not finished its steps.
    extern "C" fn running(env: napi_env, _info: napi_callback_info) -> napi_value {
        let r = G.with(|g| g.borrow().thread.as_ref().is_some_and(|h| !h.is_finished()));
        num(env, if r { 1.0 } else { 0.0 })
    }

    /// `take(buf, ids, calls, res, what)`: what bit 0, the committed batches
    /// (A-R: whole items into `buf`, each record's row id into `ids`) or the
    /// notices (B-R, into `buf`); bit 1, the calls, into `calls`. `res`
    /// gets: bytes into buf, ids, bytes into calls, calls, batches taken,
    /// batches committed so far, steps whose output was taken. A-R's
    /// items stay whole: those that do not fit wait for the next take.
    extern "C" fn take(env: napi_env, info: napi_callback_info) -> napi_value {
        let (argv, argc) = args(env, info);
        let Some(what) = (argc == 5).then(|| whole(env, argv[4])).flatten() else {
            return throw(env, b"p4-rust-judge: take(buf, ids, calls, res, what)\0");
        };
        let (Some(a), Some(b), Some(c), Some(d)) = (
            typed(env, argv[0], UINT8_ARRAY, 1),
            typed(env, argv[1], UINT32_ARRAY, 4),
            typed(env, argv[2], UINT8_ARRAY, 1),
            typed(env, argv[3], FLOAT64_ARRAY, 8),
        ) else {
            return throw(env, b"p4-rust-judge: take's arrays: Uint8Array, Uint32Array, Uint8Array, Float64Array\0");
        };
        let Some(sh) = shared() else { return throw(env, b"p4-rust-judge: take needs setup\0") };
        let Some([buf, ids, calls, res]) = slices([a, b, c, d]) else {
            return throw(env, b"p4-rust-judge: take's arrays overlap\0");
        };
        sh.add(C_TAKES, 1);
        let (mut nb, mut ni, mut nc, mut ncalls, mut batches) = (0usize, 0usize, 0usize, 0u64, 0u64);
        if what & 1 != 0 {
            if sh.form == 0 {
                let mut q = lock(&sh.out);
                // Whole items that fit, and their records' ids.
                let mut end = 0;
                let mut recs = 0usize;
                let mut items = 0u64;
                while end + 5 <= q.items.len() {
                    let body =
                        u32::from_le_bytes([q.items[end + 1], q.items[end + 2], q.items[end + 3], q.items[end + 4]])
                            as usize;
                    let next = end + 5 + body;
                    let b0 = end + 5 + kernel::GROUP.len();
                    let count =
                        u32::from_le_bytes([q.items[b0 + 55], q.items[b0 + 56], q.items[b0 + 57], q.items[b0 + 58]])
                            as usize;
                    if next > buf.len() || (recs + count) * 4 > ids.len() {
                        break;
                    }
                    end = next;
                    recs += count;
                    items += 1;
                }
                buf[..end].copy_from_slice(&q.items[..end]);
                put_u32s(ids, 0, &q.ids[..recs]);
                q.items.drain(..end);
                q.ids.drain(..recs);
                q.batches -= items;
                nb = end;
                ni = recs;
                batches = items;
                drop(q);
                sh.taken.fetch_add(items, Ordering::Release);
            } else if let Some(mut st) = sh.try_whole() {
                let total = st.batches;
                if let Ok(n) = st.take(buf) {
                    nb = n;
                    batches = total.saturating_sub(sh.taken.load(Ordering::Acquire));
                    sh.taken.store(total, Ordering::Release);
                }
            }
        }
        if what & 2 != 0 {
            let mut q = lock(&sh.out);
            if q.calls.len() <= calls.len() {
                let n = q.calls.len();
                calls[..n].copy_from_slice(&q.calls);
                q.calls.clear();
                nc = n;
                ncalls = q.ncalls;
                q.ncalls = 0;
            }
        }
        // Read after the calls were copied: every batch a call's guard can
        // rest on (those committed before its step) is counted here.
        let committed = sh.committed.load(Ordering::Acquire);
        // Steps whose output this take saw (for the paced reading: a window
        // that held two steps).
        let out = sh.steps_out.load(Ordering::Acquire);
        let steps = if what & 1 != 0 && nb > 0 { out - sh.steps_taken.swap(out, Ordering::AcqRel) } else { 0 };
        put_f64s(res, &[f(nb as u64), f(ni as u64), f(nc as u64), f(ncalls), f(batches), f(committed), f(steps)]);
        num(env, f(nb as u64))
    }

    /// `handIn(bytes, len)`: writes JavaScript made for method calls, and its
    /// refusals, as asks; the kernel judges them at its next step.
    extern "C" fn hand_in(env: napi_env, info: napi_callback_info) -> napi_value {
        let (argv, argc) = args(env, info);
        let Some(len) = (argc == 2).then(|| whole(env, argv[1])).flatten().and_then(|n| usize::try_from(n).ok()) else {
            return throw(env, b"p4-rust-judge: handIn(bytes, len)\0");
        };
        let Some(a) = typed(env, argv[0], UINT8_ARRAY, 1) else {
            return throw(env, b"p4-rust-judge: handIn takes a Uint8Array\0");
        };
        let Some(sh) = shared() else { return throw(env, b"p4-rust-judge: handIn needs setup\0") };
        let Some([b]) = slices([a]) else { return throw(env, b"p4-rust-judge: handIn\0") };
        let Some(b) = b.get(..len) else { return throw(env, b"p4-rust-judge: handIn's len runs past the bytes\0") };
        lock(&sh.inbox).extend_from_slice(b);
        sh.add(C_HANDINS, 1);
        num(env, f(len as u64))
    }

    /// `get(key, klen, out, res)`: B-R's row as `data` knows it, into `out`;
    /// `res[0]` gets its version as `data` knows it. Returns the length, or
    /// -1 when the row is not live.
    extern "C" fn get(env: napi_env, info: napi_callback_info) -> napi_value {
        let (argv, argc) = args(env, info);
        let Some(klen) = (argc == 4).then(|| whole(env, argv[1])).flatten().and_then(|n| usize::try_from(n).ok())
        else {
            return throw(env, b"p4-rust-judge: get(key, klen, out, res)\0");
        };
        let (Some(a), Some(b), Some(c)) = (
            typed(env, argv[0], UINT8_ARRAY, 1),
            typed(env, argv[2], UINT8_ARRAY, 1),
            typed(env, argv[3], FLOAT64_ARRAY, 8),
        ) else {
            return throw(env, b"p4-rust-judge: get's arrays\0");
        };
        let Some(sh) = shared() else { return throw(env, b"p4-rust-judge: get needs setup\0") };
        let Some([k, out, res]) = slices([a, b, c]) else {
            return throw(env, b"p4-rust-judge: get's arrays overlap\0");
        };
        sh.add(C_GETS, 1);
        let Some(k) = k.get(..klen) else { return throw(env, b"p4-rust-judge: get's klen\0") };
        let st = sh.read();
        let n = match st.read_ver(k) {
            None => -1.0,
            Some((v, ver)) => {
                let Some(d) = out.get_mut(..v.len()) else {
                    return throw(env, b"p4-rust-judge: get's buffer is too small\0");
                };
                d.copy_from_slice(v);
                put_f64s(res, &[f(ver)]);
                f(v.len() as u64)
            }
        };
        num(env, n)
    }

    /// `slotOf(key, klen)`: B-R's slot of a row `data` knows as live, or -1.
    extern "C" fn slot_of(env: napi_env, info: napi_callback_info) -> napi_value {
        let (argv, argc) = args(env, info);
        let Some(klen) = (argc == 2).then(|| whole(env, argv[1])).flatten().and_then(|n| usize::try_from(n).ok())
        else {
            return throw(env, b"p4-rust-judge: slotOf(key, klen)\0");
        };
        let Some(a) = typed(env, argv[0], UINT8_ARRAY, 1) else { return throw(env, b"p4-rust-judge: slotOf\0") };
        let Some(sh) = shared() else { return throw(env, b"p4-rust-judge: slotOf needs setup\0") };
        let Some([k]) = slices([a]) else { return throw(env, b"p4-rust-judge: slotOf\0") };
        let Some(k) = k.get(..klen) else { return throw(env, b"p4-rust-judge: slotOf's klen\0") };
        let s = sh.read().slot_of(k);
        num(env, s.map_or(-1.0, |s| f(s as u64)))
    }

    /// `rowAt(slot, out)`: B-R's slot's value as `data` knows it; its length or -1.
    extern "C" fn row_at(env: napi_env, info: napi_callback_info) -> napi_value {
        let (argv, argc) = args(env, info);
        let Some(slot) = (argc == 2).then(|| whole(env, argv[0])).flatten().and_then(|n| usize::try_from(n).ok())
        else {
            return throw(env, b"p4-rust-judge: rowAt(slot, out)\0");
        };
        let Some(a) = typed(env, argv[1], UINT8_ARRAY, 1) else { return throw(env, b"p4-rust-judge: rowAt\0") };
        let Some(sh) = shared() else { return throw(env, b"p4-rust-judge: rowAt needs setup\0") };
        let Some([out]) = slices([a]) else { return throw(env, b"p4-rust-judge: rowAt\0") };
        let st = sh.read();
        let n = match st.read_slot(slot) {
            None => -1.0,
            Some(v) => {
                let Some(d) = out.get_mut(..v.len()) else { return throw(env, b"p4-rust-judge: rowAt's buffer\0") };
                d.copy_from_slice(v);
                f(v.len() as u64)
            }
        };
        num(env, n)
    }

    /// `size()`: B-R's live rows as `data` knows them.
    extern "C" fn size(env: napi_env, _info: napi_callback_info) -> napi_value {
        let n = shared().map_or(0, |sh| sh.read().size());
        num(env, f(n as u64))
    }

    /// `stats(f64s)`: the counters (see `C_*`), then batches committed and
    /// taken, records the store applied (B-R), calls not yet answered, and
    /// the bytes Rust holds for the rows: the table from key to id (A-R) or
    /// the store (B-R), and the judge's tables.
    extern "C" fn stats(env: napi_env, info: napi_callback_info) -> napi_value {
        let (argv, argc) = args(env, info);
        let Some(a) = (argc == 1).then(|| typed(env, argv[0], FLOAT64_ARRAY, 8)).flatten() else {
            return throw(env, b"p4-rust-judge: stats(f64s)\0");
        };
        let Some(sh) = shared() else { return throw(env, b"p4-rust-judge: stats needs setup\0") };
        let Some([out]) = slices([a]) else { return throw(env, b"p4-rust-judge: stats\0") };
        let mut vals: Vec<f64> = sh.c.iter().map(|x| f(x.load(Ordering::Relaxed))).collect();
        vals.push(f(sh.committed.load(Ordering::Acquire)));
        vals.push(f(sh.taken.load(Ordering::Acquire)));
        let (applied, store_bytes) = {
            let st = sh.read();
            (st.applied, if sh.form == 1 { st.bytes_held() } else { 0 })
        };
        vals.push(f(applied));
        let (pending, kbytes) = G.with(|g| {
            let g = g.borrow();
            g.kernel.as_ref().map_or((0, 0), |k| {
                (k.feeder.pending(), k.judge.bytes_held() + k.index.as_ref().map_or(0, Index::bytes_held))
            })
        });
        vals.push(f(pending as u64));
        vals.push(f((store_bytes + kbytes) as u64));
        put_f64s(out, &vals);
        num(env, f(vals.len() as u64))
    }

    /// `versions(f64s, from)`: the judge's log-end version of rows `from`
    /// on, as many as fit. Only when no thread runs.
    extern "C" fn versions(env: napi_env, info: napi_callback_info) -> napi_value {
        let (argv, argc) = args(env, info);
        let Some(from) = (argc == 2).then(|| whole(env, argv[1])).flatten().and_then(|n| usize::try_from(n).ok())
        else {
            return throw(env, b"p4-rust-judge: versions(f64s, from)\0");
        };
        let Some(a) = typed(env, argv[0], FLOAT64_ARRAY, 8) else { return throw(env, b"p4-rust-judge: versions\0") };
        let Some([out]) = slices([a]) else { return throw(env, b"p4-rust-judge: versions\0") };
        let n = G.with(|g| {
            let g = g.borrow();
            let k = g.kernel.as_ref()?;
            let vs: Vec<f64> = k.judge.versions.iter().skip(from).take(out.len() / 8).map(|&v| f(v)).collect();
            put_f64s(out, &vs);
            Some(vs.len())
        });
        match n {
            Some(n) => num(env, f(n as u64)),
            None => throw(env, b"p4-rust-judge: versions needs setup and no running thread\0"),
        }
    }

    /// `audit(on)` turns the judge's audit on (1) or off (0); `audit(f64s)`
    /// (a Float64Array) moves the entries kept so far into it: row, guard,
    /// version or 2^64 - 1 (refused), 1 when JavaScript made the write.
    /// Returns the entries moved. Only when no thread runs.
    extern "C" fn audit(env: napi_env, info: napi_callback_info) -> napi_value {
        let (argv, argc) = args(env, info);
        if argc != 1 {
            return throw(env, b"p4-rust-judge: audit(on) or audit(f64s)\0");
        }
        if let Some(on) = whole(env, argv[0]) {
            let ok = G.with(|g| {
                let mut g = g.borrow_mut();
                let k = g.kernel.as_mut()?;
                k.judge.audit = (on == 1).then(Vec::new);
                Some(())
            });
            return if ok.is_some() { num(env, 0.0) } else { throw(env, b"p4-rust-judge: audit needs setup\0") };
        }
        let Some(a) = typed(env, argv[0], FLOAT64_ARRAY, 8) else { return throw(env, b"p4-rust-judge: audit\0") };
        let Some([out]) = slices([a]) else { return throw(env, b"p4-rust-judge: audit\0") };
        let n = G.with(|g| {
            let mut g = g.borrow_mut();
            let k = g.kernel.as_mut()?;
            let au = k.judge.audit.as_mut()?;
            let fit = (out.len() / 32).min(au.len());
            let vals: Vec<f64> = au.drain(..fit).flat_map(|e| e.map(f)).collect();
            put_f64s(out, &vals);
            Some(fit)
        });
        match n {
            Some(n) => num(env, f(n as u64)),
            None => throw(env, b"p4-rust-judge: audit is off or a thread runs\0"),
        }
    }

    /// `plant(kind, n)`: a planted mistake for the check. kind 1, the judge
    /// reads each row's version as last applied, not at the log end; 2, it
    /// takes JavaScript's writes without testing their guard; 3 (B-R), the
    /// fold loses every n-th field write.
    extern "C" fn plant(env: napi_env, info: napi_callback_info) -> napi_value {
        let (argv, argc) = args(env, info);
        let (Some(kind), Some(n)) = (whole(env, argv[0]), (argc == 2).then(|| whole(env, argv[1])).flatten()) else {
            return throw(env, b"p4-rust-judge: plant(kind, n)\0");
        };
        let ok = G.with(|g| {
            let mut g = g.borrow_mut();
            if kind == 3 {
                g.shared.as_ref()?.write().plant_skip = n;
                return Some(());
            }
            let k = g.kernel.as_mut()?;
            k.judge.plant = u32::try_from(kind).ok()?;
            Some(())
        });
        if ok.is_none() {
            return throw(env, b"p4-rust-judge: plant needs setup\0");
        }
        num(env, 0.0)
    }

    #[allow(unsafe_code)] // a call into Node; the block says why it is sound
    fn define(
        env: napi_env,
        exports: napi_value,
        name: &'static [u8],
        cb: extern "C" fn(napi_env, napi_callback_info) -> napi_value,
    ) {
        let mut fun = ptr::null_mut();
        // SAFETY: `name` ends in a zero byte and `cb` has the signature Node
        // calls; `fun` is a local Node writes the new function into.
        let st = unsafe {
            napi_create_function(env, name.as_ptr().cast(), name.len() - 1, Some(cb), ptr::null_mut(), &mut fun)
        };
        if st == NAPI_OK {
            // SAFETY: `exports` is the object Node passed in; `name` ends in a zero byte.
            unsafe { napi_set_named_property(env, exports, name.as_ptr().cast(), fun) };
        }
    }

    /// Node finds the module's start by this exact name.
    #[allow(unsafe_code)] // an unmangled name is what Node looks up; nothing else is unsafe here
    #[no_mangle]
    pub extern "C" fn napi_register_module_v1(env: napi_env, exports: napi_value) -> napi_value {
        define(env, exports, b"setup\0", setup);
        define(env, exports, b"step\0", step);
        define(env, exports, b"start\0", start);
        define(env, exports, b"stop\0", stop);
        define(env, exports, b"running\0", running);
        define(env, exports, b"take\0", take);
        define(env, exports, b"handIn\0", hand_in);
        define(env, exports, b"get\0", get);
        define(env, exports, b"slotOf\0", slot_of);
        define(env, exports, b"rowAt\0", row_at);
        define(env, exports, b"size\0", size);
        define(env, exports, b"stats\0", stats);
        define(env, exports, b"versions\0", versions);
        define(env, exports, b"audit\0", audit);
        define(env, exports, b"plant\0", plant);
        exports
    }

    /// The N-API version the module is built against.
    #[allow(unsafe_code)] // an unmangled name is what Node looks up
    #[no_mangle]
    pub extern "C" fn node_api_module_get_api_version_v1() -> i32 {
        8
    }
}
