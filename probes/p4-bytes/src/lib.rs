//! Probe P4-bytes: READY 3.6's experiment on rows held as bytes in Rust.
//!
//! Rust holds the rows as bytes (key, version, value), applies committed
//! records to them, and answers reads by key. JavaScript reads the rows
//! through `data`'s store, which the probe swaps for one backed by this addon
//! (the second backing V5-21 item 3 places inside `data`). The stand-in for
//! the kernel is P4's: judged records commit at once, in batches of 256.
//!
//! Two ways to apply, chosen by `mode`:
//! - 0, on the main thread: `take` applies what was committed, then hands up
//!   the notices. The apply is inside the crossing.
//! - 1, on a thread of its own: `handIn` sends each committed batch to an
//!   apply thread; `take` hands up the notices of what it has applied. Reads
//!   see the rows as `data` was last told (the store's shadow).
//!
//! No outside crates. `unsafe` is only what Node's C interface needs. Each
//! use says why it is sound.

pub mod kernel;
pub mod store;
pub mod value;

#[cfg(not(test))]
mod node {
    //! The boundary with Node: its C interface (N-API), declared by hand, as
    //! P4's.

    use crate::kernel::{self, Commit, Feeder, BATCH};
    use crate::store::{Refused, Span, Store};
    use std::cell::RefCell;
    use std::ffi::{c_char, c_void};
    use std::ptr;
    use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
    use std::sync::mpsc::{channel, Sender};
    use std::sync::{Arc, Mutex, RwLock, RwLockReadGuard, RwLockWriteGuard};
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

    const NAPI_OK: napi_status = 0;
    const UINT8_ARRAY: i32 = 1;
    const FLOAT64_ARRAY: i32 = 8;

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
        fn napi_throw_error(env: napi_env, code: *const c_char, msg: *const c_char) -> napi_status;
    }

    /// The rows, shared by the main thread, the apply thread and the feeder.
    #[derive(Debug, Default)]
    struct Shared {
        store: RwLock<Store>,
        /// Batches the apply thread has applied.
        applied: AtomicU64,
        /// Its time applying, in nanoseconds.
        apply_ns: AtomicU64,
        /// The feeder's committed items for JavaScript to fold (form A).
        items: Mutex<Vec<u8>>,
        /// While set, the apply thread waits before its next batch (the
        /// check uses it to judge writes against batches not yet applied).
        hold: AtomicBool,
        /// Main-thread reads waiting for the lock: the apply thread lets them
        /// in between chunks of a batch.
        readers: AtomicU32,
    }

    /// Records an apply thread applies under one hold of the lock.
    const CHUNK: usize = 8;

    impl Shared {
        fn read(&self) -> RwLockReadGuard<'_, Store> {
            self.readers.fetch_add(1, Ordering::Relaxed);
            let g = self.store.read().unwrap_or_else(std::sync::PoisonError::into_inner);
            self.readers.fetch_sub(1, Ordering::Relaxed);
            g
        }
        fn write(&self) -> RwLockWriteGuard<'_, Store> {
            self.store.write().unwrap_or_else(std::sync::PoisonError::into_inner)
        }
        /// The store for `take`, if the apply thread is not holding it and is
        /// not part way through a batch: `take` hands up nothing rather than
        /// wait, and the next take gets it.
        fn try_whole(&self) -> Option<RwLockWriteGuard<'_, Store>> {
            let st = match self.store.try_write() {
                Ok(st) => st,
                Err(std::sync::TryLockError::Poisoned(e)) => e.into_inner(),
                Err(std::sync::TryLockError::WouldBlock) => return None,
            };
            (!st.in_batch()).then_some(st)
        }
        /// Applies one committed batch from a thread of the addon's, in chunks,
        /// letting the main thread's reads in between them. `take` waits for
        /// the whole batch.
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
                let end = (i + CHUNK).min(spans.len());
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

    /// What the feeder measured.
    #[derive(Debug, Default)]
    struct Fed {
        batches: u64,
        records: u64,
        make_ns: u64,
        apply_ns: u64,
        wall_ns: u64,
        late_max_ns: u64,
        per_batch: Vec<u32>,
    }

    /// Main-thread state.
    #[derive(Debug, Default)]
    struct Global {
        shared: Arc<Shared>,
        commit: Commit,
        thread: bool,
        pending: Vec<Vec<u8>>,
        tx: Option<Sender<Vec<u8>>>,
        worker: Option<JoinHandle<()>>,
        sent: u64,
        waits: u64,
        feeder: Option<(Arc<AtomicBool>, JoinHandle<Fed>)>,
        fed: Fed,
        vs_spans: Vec<(usize, usize)>,
        vs_hs: Vec<u32>,
        vs_out: Vec<Option<u64>>,
        rows: u32,
        hand_in_calls: u64,
        take_calls: u64,
        read_calls: u64,
    }

    /// Batches the apply thread may lag behind before `handIn` waits.
    const IN_FLIGHT: u64 = 16;

    thread_local! {
        static G: RefCell<Global> = RefCell::new(Global::default());
    }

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
            return throw(env, b"p4-bytes: could not make a number\0");
        }
        out
    }

    #[allow(clippy::cast_precision_loss)]
    fn f(v: u64) -> f64 {
        v as f64
    }

    #[allow(clippy::cast_precision_loss)]
    fn fz(v: usize) -> f64 {
        v as f64
    }

    /// The call's arguments, up to four.
    #[allow(unsafe_code)] // a call into Node; the block says why it is sound
    fn args(env: napi_env, info: napi_callback_info) -> ([napi_value; 4], usize) {
        let mut argv = [ptr::null_mut(); 4];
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

    fn index(env: napi_env, v: napi_value) -> Option<usize> {
        whole(env, v).and_then(|n| usize::try_from(n).ok())
    }

    /// Runs `f` over the bytes of a typed array of the given kind. As P4's.
    #[allow(unsafe_code)] // a call into Node; the block says why it is sound
    fn with_bytes<R>(
        env: napi_env,
        v: napi_value,
        kind: i32,
        size: usize,
        f: impl FnOnce(&mut [u8]) -> R,
    ) -> Option<R> {
        let mut k = -1;
        let mut len = 0usize;
        let mut data: *mut c_void = ptr::null_mut();
        // SAFETY: every out-pointer is a local; Node checks that `v` is a typed array.
        let st =
            unsafe { napi_get_typedarray_info(env, v, &mut k, &mut len, &mut data, ptr::null_mut(), ptr::null_mut()) };
        if st != NAPI_OK || k != kind {
            return None;
        }
        if len == 0 || data.is_null() {
            return Some(f(&mut []));
        }
        // SAFETY: Node says `data` points at the array's first element, with
        // `len` elements of `size` bytes after it. The array is an argument of
        // this call, so it stays alive and in place until the call returns,
        // and the slice does not leave `f`. No JavaScript runs during the call,
        // and no other thread is given these bytes, so nothing else reads or
        // writes them while `f` holds them.
        let bytes = unsafe { std::slice::from_raw_parts_mut(data.cast::<u8>(), len * size) };
        Some(f(bytes))
    }

    /// Two typed arrays of bytes at once. They must not be the same array.
    fn with_two<R>(
        env: napi_env,
        a: napi_value,
        b: napi_value,
        f: impl FnOnce(&mut [u8], &mut [u8]) -> R,
    ) -> Option<R> {
        if a == b {
            return None;
        }
        with_bytes(env, a, UINT8_ARRAY, 1, |x| with_bytes(env, b, UINT8_ARRAY, 1, |y| f(x, y))).flatten()
    }

    fn put_f64s(dst: &mut [u8], vals: &[f64]) {
        for (i, v) in vals.iter().enumerate() {
            if let Some(d) = dst.get_mut(i * 8..i * 8 + 8) {
                d.copy_from_slice(&v.to_le_bytes());
            }
        }
    }

    fn now_ms() -> u64 {
        SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
    }

    fn ns(d: Duration) -> u64 {
        u64::try_from(d.as_nanos()).unwrap_or(u64::MAX)
    }

    /// Waits until the apply thread has applied every batch handed in.
    fn drain(g: &Global) {
        while g.shared.applied.load(Ordering::Acquire) < g.sent {
            std::thread::yield_now();
        }
    }

    // ── the calls ──────────────────────────────────────────────────────────

    /// `setup(rows, mode)`: a new store with `rows` rows; mode 0 applies on
    /// the main thread, 1 on an apply thread. Notices on. Mode 2 is mode 1
    /// with the shadow off: the planted mistake that lets reads run ahead of
    /// what `data` was told. Mode 3 holds no rows: only the feeder, over
    /// `rows` keys, for a copy whose rows are `data`'s objects.
    extern "C" fn setup(env: napi_env, info: napi_callback_info) -> napi_value {
        let (argv, argc) = args(env, info);
        let (Some(rows), Some(mode)) = (whole(env, argv[0]), (argc == 2).then(|| whole(env, argv[1])).flatten()) else {
            return throw(env, b"p4-bytes: setup(rows, mode)\0");
        };
        let Ok(rows) = u32::try_from(rows) else { return throw(env, b"p4-bytes: too many rows\0") };
        if mode > 3 {
            return throw(env, b"p4-bytes: setup's mode is 0 to 3\0");
        }
        stop_all();
        let held = if mode == 3 { 0 } else { rows };
        let mut st = Store::with_capacity(held as usize);
        st.fill(held);
        st.notify = true;
        st.shadowing = mode == 1;
        let shared = Arc::new(Shared { store: RwLock::new(st), ..Shared::default() });
        G.with(|g| {
            let mut g = g.borrow_mut();
            *g = Global { shared: shared.clone(), thread: mode == 1 || mode == 2, rows, ..Global::default() };
            if mode == 1 || mode == 2 {
                let (tx, rx) = channel::<Vec<u8>>();
                let sh = shared.clone();
                g.worker = Some(std::thread::spawn(move || {
                    let mut spans = Vec::new();
                    while let Ok(b) = rx.recv() {
                        while sh.hold.load(Ordering::Acquire) {
                            std::thread::yield_now();
                        }
                        let t = Instant::now();
                        sh.apply_chunked(&b, &mut spans);
                        sh.apply_ns.fetch_add(ns(t.elapsed()), Ordering::Relaxed);
                        sh.applied.fetch_add(1, Ordering::Release);
                    }
                }));
                g.tx = Some(tx);
            }
        });
        num(env, fz(rows as usize))
    }

    /// Stops the apply thread and the feeder.
    fn stop_all() {
        G.with(|g| {
            let mut g = g.borrow_mut();
            g.tx = None;
            if let Some(w) = g.worker.take() {
                let _ = w.join();
            }
            if let Some((stop, h)) = g.feeder.take() {
                stop.store(true, Ordering::Relaxed);
                let _ = h.join();
            }
        });
    }

    /// `handIn(bytes, len, count)`: commits judged records (SHAPES 5.2).
    extern "C" fn hand_in(env: napi_env, info: napi_callback_info) -> napi_value {
        let (argv, argc) = args(env, info);
        let (Some(len), Some(count)) = (index(env, argv[1]), whole(env, argv[2])) else {
            return throw(env, b"p4-bytes: handIn(bytes, len, count)\0");
        };
        if argc != 3 {
            return throw(env, b"p4-bytes: handIn(bytes, len, count)\0");
        }
        let Ok(count) = u32::try_from(count) else { return throw(env, b"p4-bytes: count\0") };
        let now = now_ms();
        let got = G.with(|g| {
            let mut g = g.borrow_mut();
            g.hand_in_calls += 1;
            let g = &mut *g;
            with_bytes(env, argv[0], UINT8_ARRAY, 1, |b| {
                let Some(b) = b.get(..len) else { return Err(kernel::Refused::Framing) };
                let mut batches = Vec::new();
                let r = g.commit.hand_in(b, count, now, |batch| batches.push(batch));
                if g.thread {
                    if let Some(tx) = &g.tx {
                        for batch in batches {
                            g.sent += 1;
                            let _ = tx.send(batch);
                        }
                    }
                    if g.sent - g.shared.applied.load(Ordering::Acquire) > IN_FLIGHT {
                        g.waits += 1;
                        while g.sent - g.shared.applied.load(Ordering::Acquire) > IN_FLIGHT {
                            std::thread::yield_now();
                        }
                    }
                } else {
                    g.pending.extend(batches);
                }
                r
            })
        });
        match got {
            None => throw(env, b"p4-bytes: handIn takes a Uint8Array\0"),
            Some(Err(r)) => throw(env, r.message()),
            Some(Ok(n)) => num(env, f(u64::from(n))),
        }
    }

    /// `take(bytes)`: on the main thread, applies what was committed first.
    /// Then fills the buffer with the notices and returns how many bytes.
    extern "C" fn take(env: napi_env, info: napi_callback_info) -> napi_value {
        let (argv, argc) = args(env, info);
        if argc != 1 {
            return throw(env, b"p4-bytes: take(bytes)\0");
        }
        let got = G.with(|g| {
            let mut g = g.borrow_mut();
            g.take_calls += 1;
            let pending = std::mem::take(&mut g.pending);
            let shared = g.shared.clone();
            with_bytes(env, argv[0], UINT8_ARRAY, 1, |dst| {
                let Some(mut st) = shared.try_whole() else { return Ok(0) };
                for b in &pending {
                    if st.apply_batch(b).is_err() {
                        return Err(Refused::Framing);
                    }
                }
                st.take(dst)
            })
        });
        match got {
            None => throw(env, b"p4-bytes: take takes a Uint8Array\0"),
            Some(Err(r)) => throw(env, r.message()),
            Some(Ok(n)) => num(env, fz(n)),
        }
    }

    /// `versions(keys, n, out)`: `keys` holds `n` keys, each as `text`; fills
    /// the Float64Array `out` with each row's newest version, or -1. Returns
    /// how many committed batches were not yet applied when it began: when 0,
    /// these versions include every write handed in.
    extern "C" fn versions(env: napi_env, info: napi_callback_info) -> napi_value {
        let (argv, argc) = args(env, info);
        let Some(n) = (argc == 3).then(|| index(env, argv[1])).flatten() else {
            return throw(env, b"p4-bytes: versions(keys, n, out)\0");
        };
        let got = G.with(|g| {
            let mut g = g.borrow_mut();
            let g = &mut *g;
            let inflight =
                if g.thread { g.sent - g.shared.applied.load(Ordering::Acquire) } else { g.pending.len() as u64 };
            let shared = g.shared.clone();
            let (spans, hs, vals) = (&mut g.vs_spans, &mut g.vs_hs, &mut g.vs_out);
            with_bytes(env, argv[0], UINT8_ARRAY, 1, |keys| {
                spans.clear();
                let mut p = 0;
                for _ in 0..n {
                    let (s, e) = crate::value::text_end(keys, p)?;
                    spans.push((s, e));
                    p = e;
                }
                shared.read().versions(spans.iter().map(|&(s, e)| &keys[s..e]), hs, vals);
                with_bytes(env, argv[2], FLOAT64_ARRAY, 8, |out| {
                    for (i, v) in vals.iter().enumerate() {
                        let d = out.get_mut(i * 8..i * 8 + 8)?;
                        d.copy_from_slice(&v.map_or(-1.0, f).to_le_bytes());
                    }
                    Some(inflight)
                })
                .flatten()
            })
            .flatten()
        });
        match got {
            Some(inflight) => num(env, f(inflight)),
            None => throw(env, b"p4-bytes: versions takes keys as text and a Float64Array big enough\0"),
        }
    }

    /// `get(key, klen, out)`: a row's value as `data` knows it, into `out`.
    /// Returns its length, or -1 when the row is not live.
    extern "C" fn get(env: napi_env, info: napi_callback_info) -> napi_value {
        let (argv, argc) = args(env, info);
        let Some(klen) = (argc == 3).then(|| index(env, argv[1])).flatten() else {
            return throw(env, b"p4-bytes: get(key, klen, out)\0");
        };
        let got = G.with(|g| {
            let mut g = g.borrow_mut();
            g.read_calls += 1;
            let shared = g.shared.clone();
            with_two(env, argv[0], argv[2], |k, out| {
                let st = shared.read();
                match st.read(k.get(..klen)?) {
                    None => Some(-1.0),
                    Some(v) => {
                        out.get_mut(..v.len())?.copy_from_slice(v);
                        Some(fz(v.len()))
                    }
                }
            })
            .flatten()
        });
        match got {
            Some(n) => num(env, n),
            None => throw(env, b"p4-bytes: get: bad key or a buffer too small\0"),
        }
    }

    /// `slotOf(key, klen)`: the row's slot, or -1.
    extern "C" fn slot_of(env: napi_env, info: napi_callback_info) -> napi_value {
        let (argv, argc) = args(env, info);
        let Some(klen) = (argc == 2).then(|| index(env, argv[1])).flatten() else {
            return throw(env, b"p4-bytes: slotOf(key, klen)\0");
        };
        let shared = G.with(|g| g.borrow().shared.clone());
        let got = with_bytes(env, argv[0], UINT8_ARRAY, 1, |k| {
            let st = shared.read();
            k.get(..klen).map(|k| st.slot_of(k).map_or(-1.0, fz))
        })
        .flatten();
        match got {
            Some(n) => num(env, n),
            None => throw(env, b"p4-bytes: slotOf: bad key\0"),
        }
    }

    /// `rowAt(slot, out)`: a slot's value as `data` knows it; length or -1.
    extern "C" fn row_at(env: napi_env, info: napi_callback_info) -> napi_value {
        let (argv, argc) = args(env, info);
        let Some(slot) = (argc == 2).then(|| index(env, argv[0])).flatten() else {
            return throw(env, b"p4-bytes: rowAt(slot, out)\0");
        };
        let shared = G.with(|g| g.borrow().shared.clone());
        let got = with_bytes(env, argv[1], UINT8_ARRAY, 1, |out| {
            let st = shared.read();
            match st.read_slot(slot) {
                None => Some(-1.0),
                Some(v) => {
                    out.get_mut(..v.len())?.copy_from_slice(v);
                    Some(fz(v.len()))
                }
            }
        })
        .flatten();
        match got {
            Some(n) => num(env, n),
            None => throw(env, b"p4-bytes: rowAt: a buffer too small\0"),
        }
    }

    /// `put(bytes, klen, vlen)`: `data`'s own write of a whole row through its
    /// store: the key, then the value. Only when nothing is in flight.
    extern "C" fn put(env: napi_env, info: napi_callback_info) -> napi_value {
        let (argv, argc) = args(env, info);
        let (Some(klen), Some(vlen)) = (index(env, argv[1]), index(env, argv[2])) else {
            return throw(env, b"p4-bytes: put(bytes, klen, vlen)\0");
        };
        if argc != 3 {
            return throw(env, b"p4-bytes: put(bytes, klen, vlen)\0");
        }
        let (shared, idle) = G.with(|g| {
            let g = g.borrow();
            (g.shared.clone(), g.pending.is_empty() && g.shared.applied.load(Ordering::Acquire) == g.sent)
        });
        if !idle {
            return throw(env, b"p4-bytes: put while committed batches are not yet told\0");
        }
        let got = with_bytes(env, argv[0], UINT8_ARRAY, 1, |b| {
            let k = b.get(..klen)?;
            let v = b.get(klen..klen + vlen)?;
            Some(shared.write().put(k, v))
        })
        .flatten();
        match got {
            Some(was) => num(env, if was { 1.0 } else { 0.0 }),
            None => throw(env, b"p4-bytes: put: bad lengths\0"),
        }
    }

    /// `del(key, klen)`: `data`'s own remove through its store.
    extern "C" fn del(env: napi_env, info: napi_callback_info) -> napi_value {
        let (argv, argc) = args(env, info);
        let Some(klen) = (argc == 2).then(|| index(env, argv[1])).flatten() else {
            return throw(env, b"p4-bytes: del(key, klen)\0");
        };
        let shared = G.with(|g| g.borrow().shared.clone());
        let got = with_bytes(env, argv[0], UINT8_ARRAY, 1, |k| k.get(..klen).map(|k| shared.write().del(k))).flatten();
        match got {
            Some(was) => num(env, if was { 1.0 } else { 0.0 }),
            None => throw(env, b"p4-bytes: del: bad key\0"),
        }
    }

    /// `size()`: live rows as `data` knows them.
    extern "C" fn size(env: napi_env, _info: napi_callback_info) -> napi_value {
        let n = G.with(|g| g.borrow().shared.read().size());
        num(env, fz(n))
    }

    /// `dump(start, out, res)`: rows from slot `start`, each as `text` key and
    /// `text` value; `res` (Float64Array) gets the bytes filled and the next
    /// slot. Returns the bytes filled.
    extern "C" fn dump(env: napi_env, info: napi_callback_info) -> napi_value {
        let (argv, argc) = args(env, info);
        let Some(start) = (argc == 3).then(|| index(env, argv[0])).flatten() else {
            return throw(env, b"p4-bytes: dump(start, out, res)\0");
        };
        let shared = G.with(|g| g.borrow().shared.clone());
        let got = with_bytes(env, argv[1], UINT8_ARRAY, 1, |out| shared.read().dump(start, out));
        let Some((n, next)) = got else { return throw(env, b"p4-bytes: dump takes a Uint8Array\0") };
        if with_bytes(env, argv[2], FLOAT64_ARRAY, 8, |r| put_f64s(r, &[fz(n), fz(next)])).is_none() {
            return throw(env, b"p4-bytes: dump's res is a Float64Array\0");
        }
        num(env, fz(n))
    }

    /// `wait()`: until the apply thread has applied every batch handed in.
    extern "C" fn wait(env: napi_env, _info: napi_callback_info) -> napi_value {
        G.with(|g| drain(&g.borrow()));
        num(env, 0.0)
    }

    /// `stats(f64s)`: the counters, in this order: records handed in, batches
    /// committed, batches applied, records applied, records refused by the
    /// fold, live rows applied, live rows as data knows them, notice bytes
    /// waiting, the rows' bytes, nanoseconds the apply thread spent, times
    /// handIn waited for the apply thread, handIn calls, take calls, get calls.
    extern "C" fn stats(env: napi_env, info: napi_callback_info) -> napi_value {
        let (argv, _) = args(env, info);
        let vals = G.with(|g| {
            let g = g.borrow();
            let st = g.shared.read();
            [
                f(g.commit.records),
                f(g.commit.batches),
                f(st.batches),
                f(st.applied),
                f(st.refused),
                fz(st.live()),
                fz(st.size()),
                fz(st.waiting()),
                fz(st.bytes_held()),
                f(g.shared.apply_ns.load(Ordering::Relaxed)),
                f(g.waits),
                f(g.hand_in_calls),
                f(g.take_calls),
                f(g.read_calls),
            ]
        });
        match with_bytes(env, argv[0], FLOAT64_ARRAY, 8, |b| put_f64s(b, &vals)) {
            None => throw(env, b"p4-bytes: stats takes a Float64Array\0"),
            Some(()) => num(env, fz(vals.len())),
        }
    }

    /// `hold(on)`: while on (1), the apply thread waits before its next batch.
    extern "C" fn hold(env: napi_env, info: napi_callback_info) -> napi_value {
        let (argv, _) = args(env, info);
        let Some(on) = whole(env, argv[0]) else { return throw(env, b"p4-bytes: hold(0 or 1)\0") };
        G.with(|g| g.borrow().shared.hold.store(on == 1, Ordering::Release));
        num(env, 0.0)
    }

    /// `plant(n)`: the planted mistake for the check: the fold loses every
    /// n-th field write (0: none).
    extern "C" fn plant(env: napi_env, info: napi_callback_info) -> napi_value {
        let (argv, _) = args(env, info);
        let Some(n) = whole(env, argv[0]) else { return throw(env, b"p4-bytes: plant(n)\0") };
        G.with(|g| g.borrow().shared.write().plant_skip = n);
        num(env, 0.0)
    }

    /// `feedStart(kind, recordsPerSecond)`: a feeder thread makes committed
    /// batches of 256 at that rate and: kind 0 applies them with no
    /// JavaScript in the path (no notices); kind 1 applies them and leaves
    /// notices for `take`; kind 2 hands them up as items for JavaScript to
    /// fold (`takeItems`), with nothing applied in Rust.
    extern "C" fn feed_start(env: napi_env, info: napi_callback_info) -> napi_value {
        let (argv, argc) = args(env, info);
        let (Some(kind), Some(rps)) = (whole(env, argv[0]), whole(env, argv[1])) else {
            return throw(env, b"p4-bytes: feedStart(kind, recordsPerSecond)\0");
        };
        if argc != 2 || kind > 2 || rps == 0 {
            return throw(env, b"p4-bytes: feedStart(kind 0 to 2, recordsPerSecond > 0)\0");
        }
        let started = G.with(|g| {
            let mut g = g.borrow_mut();
            if g.feeder.is_some() {
                return false;
            }
            let shared = g.shared.clone();
            let rows = g.rows.max(1);
            shared.write().notify = kind == 1;
            let stop = Arc::new(AtomicBool::new(false));
            let s2 = stop.clone();
            let h = std::thread::spawn(move || feed(&shared, kind, rps, rows, &s2));
            g.feeder = Some((stop, h));
            true
        });
        if !started {
            return throw(env, b"p4-bytes: a feeder is running\0");
        }
        num(env, 0.0)
    }

    fn feed(shared: &Shared, kind: u64, rps: u64, rows: u32, stop: &AtomicBool) -> Fed {
        let mut fe = Feeder::new(rows);
        let period = Duration::from_nanos(u64::from(BATCH) * 1_000_000_000 / rps);
        let mut fed = Fed::default();
        let t0 = Instant::now();
        let mut k: u32 = 0;
        let mut item = Vec::new();
        let mut spans = Vec::new();
        while !stop.load(Ordering::Relaxed) {
            let due = t0 + period * k;
            let now = Instant::now();
            if now < due {
                let left = due - now;
                if left > Duration::from_micros(200) {
                    std::thread::sleep(left - Duration::from_micros(150));
                }
                while Instant::now() < due {
                    std::hint::spin_loop();
                }
            } else {
                fed.late_max_ns = fed.late_max_ns.max(ns(now - due));
            }
            let a = Instant::now();
            let b = fe.next_batch(BATCH, now_ms());
            let m = Instant::now();
            match kind {
                0 | 1 => shared.apply_chunked(&b, &mut spans),
                _ => {
                    item.clear();
                    kernel::item(&b, &mut item);
                    shared.items.lock().unwrap_or_else(std::sync::PoisonError::into_inner).extend_from_slice(&item);
                }
            }
            let e = Instant::now();
            fed.make_ns += ns(m - a);
            let ap = ns(e - m);
            fed.apply_ns += ap;
            fed.per_batch.push(u32::try_from(ap).unwrap_or(u32::MAX));
            fed.batches += 1;
            fed.records += u64::from(BATCH);
            k += 1;
        }
        fed.wall_ns = ns(t0.elapsed());
        fed
    }

    /// `feedStop(f64s)`: stops the feeder; fills batches, records, ns making,
    /// ns applying (or queueing items), wall ns, the latest start in ns.
    extern "C" fn feed_stop(env: napi_env, info: napi_callback_info) -> napi_value {
        let (argv, _) = args(env, info);
        let vals = G.with(|g| {
            let mut g = g.borrow_mut();
            let (stop, h) = g.feeder.take()?;
            stop.store(true, Ordering::Relaxed);
            g.fed = h.join().ok()?;
            g.shared.write().notify = true;
            let fd = &g.fed;
            Some([f(fd.batches), f(fd.records), f(fd.make_ns), f(fd.apply_ns), f(fd.wall_ns), f(fd.late_max_ns)])
        });
        let Some(vals) = vals else { return throw(env, b"p4-bytes: no feeder is running\0") };
        match with_bytes(env, argv[0], FLOAT64_ARRAY, 8, |b| put_f64s(b, &vals)) {
            None => throw(env, b"p4-bytes: feedStop takes a Float64Array\0"),
            Some(()) => num(env, 6.0),
        }
    }

    /// `feedTimes(f64s)`: each batch's apply time in ns, from the last feed.
    extern "C" fn feed_times(env: napi_env, info: napi_callback_info) -> napi_value {
        let (argv, _) = args(env, info);
        let got = G.with(|g| {
            let g = g.borrow();
            let v: Vec<f64> = g.fed.per_batch.iter().map(|&x| f(u64::from(x))).collect();
            with_bytes(env, argv[0], FLOAT64_ARRAY, 8, |b| {
                put_f64s(b, &v);
                v.len()
            })
        });
        match got {
            None => throw(env, b"p4-bytes: feedTimes takes a Float64Array\0"),
            Some(n) => num(env, fz(n)),
        }
    }

    /// `takeItems(bytes)`: the feeder's committed items (kind 2), as P4's
    /// `take` gives them: whole items, as many as fit.
    extern "C" fn take_items(env: napi_env, info: napi_callback_info) -> napi_value {
        let (argv, _) = args(env, info);
        let shared = G.with(|g| g.borrow().shared.clone());
        let got = with_bytes(env, argv[0], UINT8_ARRAY, 1, |dst| {
            let mut q = shared.items.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let mut end = 0;
            while end + 5 <= q.len() {
                let body = u32::from_le_bytes([q[end + 1], q[end + 2], q[end + 3], q[end + 4]]) as usize;
                if end + 5 + body > dst.len() {
                    break;
                }
                end += 5 + body;
            }
            dst[..end].copy_from_slice(&q[..end]);
            q.drain(..end);
            end
        });
        match got {
            None => throw(env, b"p4-bytes: takeItems takes a Uint8Array\0"),
            Some(n) => num(env, fz(n)),
        }
    }

    /// `applyBench(batches, f64s)`: Rust alone, flat out: makes `batches`
    /// committed batches first, then applies them all with no notices and
    /// times only the apply. Fills: records, ns.
    extern "C" fn apply_bench(env: napi_env, info: napi_callback_info) -> napi_value {
        let (argv, _) = args(env, info);
        let Some(n) = whole(env, argv[0]) else { return throw(env, b"p4-bytes: applyBench(batches, f64s)\0") };
        let vals = G.with(|g| {
            let g = g.borrow();
            let mut fe = Feeder::new(g.rows.max(1));
            let bs: Vec<Vec<u8>> = (0..n).map(|_| fe.next_batch(BATCH, 0)).collect();
            let mut st = g.shared.write();
            let was = st.notify;
            st.notify = false;
            let t = Instant::now();
            for b in &bs {
                let _ = st.apply_batch(b);
            }
            let el = ns(t.elapsed());
            st.notify = was;
            [f(n * u64::from(BATCH)), f(el)]
        });
        match with_bytes(env, argv[1], FLOAT64_ARRAY, 8, |b| put_f64s(b, &vals)) {
            None => throw(env, b"p4-bytes: applyBench takes a Float64Array\0"),
            Some(()) => num(env, 2.0),
        }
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
        define(env, exports, b"handIn\0", hand_in);
        define(env, exports, b"take\0", take);
        define(env, exports, b"versions\0", versions);
        define(env, exports, b"get\0", get);
        define(env, exports, b"slotOf\0", slot_of);
        define(env, exports, b"rowAt\0", row_at);
        define(env, exports, b"put\0", put);
        define(env, exports, b"del\0", del);
        define(env, exports, b"size\0", size);
        define(env, exports, b"dump\0", dump);
        define(env, exports, b"wait\0", wait);
        define(env, exports, b"stats\0", stats);
        define(env, exports, b"plant\0", plant);
        define(env, exports, b"hold\0", hold);
        define(env, exports, b"feedStart\0", feed_start);
        define(env, exports, b"feedStop\0", feed_stop);
        define(env, exports, b"feedTimes\0", feed_times);
        define(env, exports, b"takeItems\0", take_items);
        define(env, exports, b"applyBench\0", apply_bench);
        exports
    }

    /// The N-API version the module is built against.
    #[allow(unsafe_code)] // an unmangled name is what Node looks up
    #[no_mangle]
    pub extern "C" fn node_api_module_get_api_version_v1() -> i32 {
        8
    }
}
