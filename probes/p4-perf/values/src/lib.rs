//! Probe P4-perf, the stacked form: the ways that helped, together.
//!
//! The baseline is probes/p4-rust-judge's form B-R: a thread of the addon
//! stands for the kernel. Each step it takes the writes JavaScript made for
//! method calls, makes the network's writes (the feeder), judges every
//! write's `version` guard on the log-end state, commits the records at once
//! (no disk, no network, no Raft), applies them to the rows it holds as
//! bytes, and leaves notices; JavaScript tells `data` which rows changed.
//!
//! Copied from probes/p4-perf/rust (the Rust side's ways, each an option bit
//! given at setup, `engine::O_*`), with the main thread's ways of
//! probes/p4-perf/main (lean notices, the fairness rule, a wake only when
//! JavaScript has taken, so it can wait) and the slot in each notice and the
//! full pass of probes/p4-perf/reads. Several groups can still run in one
//! process (`select`); the stacked form's readings use one.
//!
//! probes/p4-perf/values adds `vals` (the four forms of SHAPES question 2)
//! and five calls for it: `vload`, `vrun`, `vrow`, `vcheck` and `veq`. The
//! rest is the stacked form's, unchanged.
//!
//! No outside crates. `unsafe` is only what Node's C interface and the
//! system's memory advice need. Each use says why it is sound.

pub mod engine;
pub mod judge;
pub mod kernel;
pub mod os;
pub mod rows;
pub mod store;
pub mod store2;
pub mod vals;
pub mod value;

#[cfg(feature = "node")]
mod node {
    //! The boundary with Node: its C interface (N-API), declared by hand, as
    //! P4's.

    use crate::engine::PLANT_NOHOLD;
    use crate::engine::{self, lock, Kernel, Shared, Waker, NC, O_GATE, O_HUGE};
    use crate::judge::{PLANT_APPLIED, PLANT_NONE};
    use crate::os::advise_huge;
    use std::cell::RefCell;
    use std::ffi::{c_char, c_void};
    use std::ptr;
    use std::sync::atomic::Ordering;
    use std::sync::Arc;
    use std::thread::JoinHandle;
    use std::time::Duration;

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

    /// A function on the JavaScript thread that a kernel thread wakes once
    /// per step (BUILD 2.2: native threads wake JavaScript once per round).
    #[derive(Debug, Clone, Copy)]
    struct Wake(napi_threadsafe_function);

    // SAFETY: Node's documentation says napi_call_threadsafe_function may be
    // called from any thread; the handle is only a pointer Node gave us, and
    // it is released on the JavaScript thread only after the kernel threads
    // that call it have been joined or have given it up.
    #[allow(unsafe_code)]
    unsafe impl Send for Wake {}
    // SAFETY: as above: calling it from several threads at once is allowed.
    #[allow(unsafe_code)]
    unsafe impl Sync for Wake {}

    impl Wake {
        #[allow(unsafe_code)] // a call into Node; the block says why it is sound
        fn call(self) {
            // SAFETY: the handle is live until `stop` releases it, which joins
            // the kernel thread first; a null data pointer is allowed with no
            // call_js callback, and Node then calls the function with no
            // arguments.
            unsafe { napi_call_threadsafe_function(self.0, ptr::null_mut(), TSFN_NONBLOCKING) };
        }
    }

    /// One group's state on the JavaScript thread.
    #[derive(Debug, Default)]
    struct Global {
        shared: Option<Arc<Shared>>,
        kernel: Option<Kernel>,
        thread: Option<JoinHandle<Kernel>>,
        wake: Option<Wake>,
    }

    /// Every group, and the one the calls act on.
    #[derive(Debug, Default)]
    struct Groups {
        cur: usize,
        list: Vec<Global>,
    }

    impl Groups {
        fn g(&mut self) -> &mut Global {
            if self.list.len() <= self.cur {
                self.list.resize_with(self.cur + 1, Global::default);
            }
            &mut self.list[self.cur]
        }
    }

    thread_local! {
        static G: RefCell<Groups> = RefCell::new(Groups::default());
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
            return throw(env, b"p4-perf: could not make a number\0");
        }
        out
    }

    #[allow(clippy::cast_precision_loss)]
    fn f(v: u64) -> f64 {
        v as f64
    }

    /// The call's arguments, up to eight.
    #[allow(unsafe_code)] // a call into Node; the block says why it is sound
    fn args(env: napi_env, info: napi_callback_info) -> ([napi_value; 8], usize) {
        let mut argv = [ptr::null_mut(); 8];
        let mut argc = argv.len();
        // SAFETY: `info` is the one Node passed to this callback; `argv` has
        // room for `argc` values, and Node writes at most that many.
        let st = unsafe { napi_get_cb_info(env, info, &mut argc, argv.as_mut_ptr(), ptr::null_mut(), ptr::null_mut()) };
        if st != NAPI_OK {
            return (argv, 0);
        }
        (argv, argc.min(argv.len()))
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

    fn shared() -> Option<Arc<Shared>> {
        G.with(|g| g.borrow_mut().g().shared.clone())
    }

    // ── the calls ──────────────────────────────────────────────────────────

    /// `select(group)`: the group the calls after it act on (0 at first).
    extern "C" fn select(env: napi_env, info: napi_callback_info) -> napi_value {
        let (argv, argc) = args(env, info);
        let Some(g) = (argc == 1).then(|| whole(env, argv[0])).flatten().and_then(|g| usize::try_from(g).ok()) else {
            return throw(env, b"p4-perf: select(group)\0");
        };
        if g >= 64 {
            return throw(env, b"p4-perf: at most 64 groups\0");
        }
        G.with(|x| x.borrow_mut().cur = g);
        num(env, f(g as u64))
    }

    /// `setup(rows, form, permille, stale, opts?, holdSteps?)`: rows `u0` to
    /// `u{rows-1}` held as bytes in Rust (form 1, B-R; form 0 is not built
    /// here); method calls in a thousand writes; one write in `stale` with an
    /// older version (0: none); opts, the ways (see engine.rs, `O_*`); the
    /// steps after which a hold ends (64).
    extern "C" fn setup(env: napi_env, info: napi_callback_info) -> napi_value {
        let (argv, argc) = args(env, info);
        let vals: Vec<Option<u64>> = argv[..argc.min(5)].iter().map(|&v| whole(env, v)).collect();
        let opts = vals.get(4).copied().flatten().and_then(|o| u32::try_from(o).ok()).unwrap_or(0);
        let (Some(Some(rows)), Some(Some(form)), Some(Some(permille)), Some(Some(stale))) =
            (vals.first(), vals.get(1), vals.get(2), vals.get(3))
        else {
            return throw(env, b"p4-perf: setup(rows, form, permille, stale, opts?)\0");
        };
        let (Ok(rows), Ok(permille)) = (u32::try_from(*rows), u32::try_from(*permille)) else {
            return throw(env, b"p4-perf: setup's numbers are too big\0");
        };
        if *form != 1 || permille > 1000 {
            return throw(env, b"p4-perf: form 1 only (B-R), permille up to 1000\0");
        }
        stop_thread();
        let advise = |r: &[(usize, usize)]| {
            if opts & O_HUGE != 0 {
                advise_huge(r);
            }
        };
        let store = engine::make_store(rows, opts, &advise);
        let shared = Arc::new(Shared::new(opts, store));
        let mut k = Kernel::new(&shared, rows, permille, *stale, opts);
        if argc > 5 {
            k.hold_steps = whole(env, argv[5]).unwrap_or(64).max(1);
        }
        if opts & O_HUGE != 0 {
            advise_huge(&[
                (k.judge.versions.as_ptr() as usize, k.judge.versions.capacity() * 8),
                (k.feeder.ver.as_ptr() as usize, k.feeder.ver.capacity() * 8),
            ]);
        }
        G.with(|g| {
            let mut g = g.borrow_mut();
            *g.g() = Global { shared: Some(shared), kernel: Some(k), ..Global::default() };
        });
        num(env, f(u64::from(rows)))
    }

    /// Stops the current group's kernel thread, if one runs, and takes its
    /// state back.
    #[allow(unsafe_code)] // a call into Node; the block says why it is sound
    fn stop_thread() {
        G.with(|g| {
            let mut gs = g.borrow_mut();
            let g = gs.g();
            if let Some(sh) = &g.shared {
                sh.stop.store(true, Ordering::Relaxed);
            }
            if let Some(h) = g.thread.take() {
                if let Ok(k) = h.join() {
                    g.kernel = Some(k);
                }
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
            return throw(env, b"p4-perf: step(n)\0");
        };
        let got = G.with(|g| {
            let mut gs = g.borrow_mut();
            let g = gs.g();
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
            None => throw(env, b"p4-perf: step needs setup and no running thread\0"),
        }
    }

    /// `start(mode, n, writesPerSecond, maxSteps, wake?, phaseUs?, armed?,
    /// coalesceUs?)`: the current group's kernel thread. mode 0 flat out;
    /// mode 1 paced, one step of `n` writes every n / writesPerSecond s from
    /// `phaseUs` after the start. With `wake` (a function), it is called
    /// after steps, in either mode: after each step, or with `armed` 1 only
    /// when JavaScript has taken since the last wake (so a main thread that
    /// waits for it is not flooded); with `coalesceUs`, a busy kernel wakes
    /// at most once in that time (see engine.rs, `WakeRule`).
    #[allow(unsafe_code)] // calls into Node; each block says why it is sound
    extern "C" fn start(env: napi_env, info: napi_callback_info) -> napi_value {
        let (argv, argc) = args(env, info);
        if argc < 4 {
            return throw(
                env,
                b"p4-perf: start(mode, n, writesPerSecond, maxSteps, wake?, phaseUs?, armed?, coalesceUs?)\0",
            );
        }
        let (Some(mode), Some(n), Some(wps), Some(max)) =
            (whole(env, argv[0]), whole(env, argv[1]), whole(env, argv[2]), whole(env, argv[3]))
        else {
            return throw(env, b"p4-perf: start's numbers\0");
        };
        let phase = if argc >= 6 { whole(env, argv[5]).unwrap_or(0) } else { 0 };
        let armed = argc >= 7 && whole(env, argv[6]) == Some(1);
        let coalesce = Duration::from_micros(if argc >= 8 { whole(env, argv[7]).unwrap_or(0) } else { 0 });
        let rule = engine::WakeRule { armed, coalesce };
        let Ok(n) = u32::try_from(n) else { return throw(env, b"p4-perf: n\0") };
        if mode > 1 || wps == 0 {
            return throw(env, b"p4-perf: mode 0 or 1, writesPerSecond > 0\0");
        }
        let mut wake = None;
        if argc >= 5 {
            let mut name = ptr::null_mut();
            let label = b"p4-perf-wake";
            // SAFETY: `label` is valid for its length; `name` is a local.
            let st = unsafe { napi_create_string_utf8(env, label.as_ptr().cast(), label.len(), &mut name) };
            if st != NAPI_OK {
                return throw(env, b"p4-perf: could not name the wake\0");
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
                return throw(env, b"p4-perf: start's wake must be a function\0");
            }
            wake = Some(Wake(t));
        }
        let ok = G.with(|g| {
            let mut gs = g.borrow_mut();
            let g = gs.g();
            if g.thread.is_some() {
                return false;
            }
            let (Some(sh), Some(k)) = (g.shared.clone(), g.kernel.take()) else { return false };
            let period = Duration::from_nanos(u64::from(n) * 1_000_000_000 / wps);
            let waker: Option<Waker> = wake.map(|w| Waker(Arc::new(move || w.call())));
            let phase = Duration::from_micros(phase);
            sh.armed.store(true, Ordering::SeqCst);
            sh.arming.store(armed, Ordering::SeqCst);
            g.thread = std::thread::Builder::new()
                .name("fero-kernel".into())
                .spawn(move || engine::run(k, sh, mode, n, period, phase, max, waker, rule))
                .ok();
            g.wake = wake;
            g.thread.is_some()
        });
        if !ok {
            return throw(env, b"p4-perf: start needs setup and no running thread\0");
        }
        num(env, 0.0)
    }

    /// `stop()`: stops the current group's kernel thread.
    extern "C" fn stop(env: napi_env, _info: napi_callback_info) -> napi_value {
        stop_thread();
        num(env, 0.0)
    }

    /// `running()`: 1 while the current group's kernel thread runs.
    extern "C" fn running(env: napi_env, _info: napi_callback_info) -> napi_value {
        let r = G.with(|g| g.borrow_mut().g().thread.as_ref().is_some_and(|h| !h.is_finished()));
        num(env, if r { 1.0 } else { 0.0 })
    }

    /// `take(buf, ids, calls, res, what)`: what bit 0, the notices, into
    /// `buf`; bit 1, the calls, into `calls`. `res` gets: bytes into buf, 0,
    /// bytes into calls, calls, batches taken, batches committed so far,
    /// steps whose output was taken, records in the notices. With way 5b, a
    /// take with nothing new reads one counter and returns, without trying
    /// the store's lock.
    extern "C" fn take(env: napi_env, info: napi_callback_info) -> napi_value {
        let (argv, argc) = args(env, info);
        let Some(what) = (argc == 5).then(|| whole(env, argv[4])).flatten() else {
            return throw(env, b"p4-perf: take(buf, ids, calls, res, what)\0");
        };
        let (Some(a), Some(b), Some(c), Some(d)) = (
            typed(env, argv[0], UINT8_ARRAY, 1),
            typed(env, argv[1], UINT32_ARRAY, 4),
            typed(env, argv[2], UINT8_ARRAY, 1),
            typed(env, argv[3], FLOAT64_ARRAY, 8),
        ) else {
            return throw(env, b"p4-perf: take's arrays: Uint8Array, Uint32Array, Uint8Array, Float64Array\0");
        };
        let Some(sh) = shared() else { return throw(env, b"p4-perf: take needs setup\0") };
        let Some([buf, _ids, calls, res]) = slices([a, b, c, d]) else {
            return throw(env, b"p4-perf: take's arrays overlap\0");
        };
        // Taken from here on: the kernel may wake JavaScript again. Set
        // before anything is read, so a step published after the reads finds
        // it set (the kernel fences too). Only when the wake rule uses it.
        if sh.arming.load(Ordering::Relaxed) {
            sh.armed.store(true, Ordering::SeqCst);
            std::sync::atomic::fence(Ordering::SeqCst);
        }
        let gate = sh.opts & O_GATE != 0;
        // Every step up to `out0` has its notices applied and its calls out.
        let out0 = sh.steps_out.load(Ordering::Acquire);
        if gate && out0 == sh.steps_taken.load(Ordering::Acquire) {
            let committed = sh.committed.load(Ordering::Acquire);
            put_f64s(res, &[0.0, 0.0, 0.0, 0.0, 0.0, f(committed), 0.0, 0.0]);
            return num(env, 0.0);
        }
        sh.add(engine::C_TAKES, 1);
        let (mut nb, mut nc, mut ncalls, mut batches, mut took) = (0usize, 0usize, 0u64, 0u64, false);
        let mut noticed = 0u64;
        if what & 1 != 0 {
            if let Some(mut st) = sh.try_whole() {
                let total = st.counts().1;
                let seen = st.noticed();
                if let Ok(n) = st.take(buf) {
                    took = true;
                    nb = n;
                    noticed = seen;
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
        // that held two steps). With the gate, only those up to `out0`, so a
        // step that ends during the take stays new for the next one.
        let steps = if gate {
            if took {
                out0 - sh.steps_taken.swap(out0, Ordering::AcqRel)
            } else {
                0
            }
        } else {
            let out = sh.steps_out.load(Ordering::Acquire);
            if what & 1 != 0 && nb > 0 {
                out - sh.steps_taken.swap(out, Ordering::AcqRel)
            } else {
                0
            }
        };
        put_f64s(res, &[f(nb as u64), 0.0, f(nc as u64), f(ncalls), f(batches), f(committed), f(steps), f(noticed)]);
        num(env, f(nb as u64))
    }

    /// `handIn(bytes, len)`: writes JavaScript made for method calls, and its
    /// refusals, as asks; the kernel judges them at its next step.
    extern "C" fn hand_in(env: napi_env, info: napi_callback_info) -> napi_value {
        let (argv, argc) = args(env, info);
        let Some(len) = (argc == 2).then(|| whole(env, argv[1])).flatten().and_then(|n| usize::try_from(n).ok()) else {
            return throw(env, b"p4-perf: handIn(bytes, len)\0");
        };
        let Some(a) = typed(env, argv[0], UINT8_ARRAY, 1) else {
            return throw(env, b"p4-perf: handIn takes a Uint8Array\0");
        };
        let Some(sh) = shared() else { return throw(env, b"p4-perf: handIn needs setup\0") };
        let Some([b]) = slices([a]) else { return throw(env, b"p4-perf: handIn\0") };
        let Some(b) = b.get(..len) else { return throw(env, b"p4-perf: handIn's len runs past the bytes\0") };
        lock(&sh.inbox).extend_from_slice(b);
        sh.add(engine::C_HANDINS, 1);
        num(env, f(len as u64))
    }

    /// `get(key, klen, out, res)`: the row as `data` knows it, into `out`;
    /// `res[0]` gets its version as `data` knows it. Returns the length, or
    /// -1 when the row is not live.
    extern "C" fn get(env: napi_env, info: napi_callback_info) -> napi_value {
        let (argv, argc) = args(env, info);
        let Some(klen) = (argc == 4).then(|| whole(env, argv[1])).flatten().and_then(|n| usize::try_from(n).ok())
        else {
            return throw(env, b"p4-perf: get(key, klen, out, res)\0");
        };
        let (Some(a), Some(b), Some(c)) = (
            typed(env, argv[0], UINT8_ARRAY, 1),
            typed(env, argv[2], UINT8_ARRAY, 1),
            typed(env, argv[3], FLOAT64_ARRAY, 8),
        ) else {
            return throw(env, b"p4-perf: get's arrays\0");
        };
        let Some(sh) = shared() else { return throw(env, b"p4-perf: get needs setup\0") };
        let Some([k, out, res]) = slices([a, b, c]) else {
            return throw(env, b"p4-perf: get's arrays overlap\0");
        };
        sh.add(engine::C_GETS, 1);
        let Some(k) = k.get(..klen) else { return throw(env, b"p4-perf: get's klen\0") };
        let st = sh.read();
        let n = match st.read_ver(k) {
            None => -1.0,
            Some((v, ver)) => {
                let Some(d) = out.get_mut(..v.len()) else {
                    return throw(env, b"p4-perf: get's buffer is too small\0");
                };
                d.copy_from_slice(v);
                put_f64s(res, &[f(ver)]);
                f(v.len() as u64)
            }
        };
        num(env, n)
    }

    /// `dump(start, out, res, slots?)`: rows from slot `start` as `data` knows
    /// them, each as `text` key then `text` value (with slots 1, its slot as
    /// a varint first), as many as fit in `out`; returns the bytes filled,
    /// and `res[1]` the next slot (a full pass for `data`'s `each`, which a
    /// view makes when it is built; probes/p4-perf/reads).
    extern "C" fn dump(env: napi_env, info: napi_callback_info) -> napi_value {
        let (argv, argc) = args(env, info);
        let Some(start) =
            (argc == 3 || argc == 4).then(|| whole(env, argv[0])).flatten().and_then(|n| usize::try_from(n).ok())
        else {
            return throw(env, b"p4-perf: dump(start, out, res, slots?)\0");
        };
        let slots = argc == 4 && whole(env, argv[3]) == Some(1);
        let (Some(a), Some(b)) = (typed(env, argv[1], UINT8_ARRAY, 1), typed(env, argv[2], FLOAT64_ARRAY, 8)) else {
            return throw(env, b"p4-perf: dump's arrays\0");
        };
        let Some(sh) = shared() else { return throw(env, b"p4-perf: dump needs setup\0") };
        let Some([out, res]) = slices([a, b]) else { return throw(env, b"p4-perf: dump's arrays overlap\0") };
        let (n, next) = sh.read().dump(start, out, slots);
        put_f64s(res, &[f(n as u64), f(next as u64)]);
        num(env, f(n as u64))
    }

    /// `slotOf(key, klen)`: the slot of a row `data` knows as live, or -1.
    extern "C" fn slot_of(env: napi_env, info: napi_callback_info) -> napi_value {
        let (argv, argc) = args(env, info);
        let Some(klen) = (argc == 2).then(|| whole(env, argv[1])).flatten().and_then(|n| usize::try_from(n).ok())
        else {
            return throw(env, b"p4-perf: slotOf(key, klen)\0");
        };
        let Some(a) = typed(env, argv[0], UINT8_ARRAY, 1) else { return throw(env, b"p4-perf: slotOf\0") };
        let Some(sh) = shared() else { return throw(env, b"p4-perf: slotOf needs setup\0") };
        let Some([k]) = slices([a]) else { return throw(env, b"p4-perf: slotOf\0") };
        let Some(k) = k.get(..klen) else { return throw(env, b"p4-perf: slotOf's klen\0") };
        let s = sh.read().slot_of(k);
        num(env, s.map_or(-1.0, |s| f(s as u64)))
    }

    /// `rowAt(slot, out)`: a slot's value as `data` knows it; its length or -1.
    extern "C" fn row_at(env: napi_env, info: napi_callback_info) -> napi_value {
        let (argv, argc) = args(env, info);
        let Some(slot) = (argc == 2).then(|| whole(env, argv[0])).flatten().and_then(|n| usize::try_from(n).ok())
        else {
            return throw(env, b"p4-perf: rowAt(slot, out)\0");
        };
        let Some(a) = typed(env, argv[1], UINT8_ARRAY, 1) else { return throw(env, b"p4-perf: rowAt\0") };
        let Some(sh) = shared() else { return throw(env, b"p4-perf: rowAt needs setup\0") };
        let Some([out]) = slices([a]) else { return throw(env, b"p4-perf: rowAt\0") };
        let st = sh.read();
        let n = match st.read_slot(slot) {
            None => -1.0,
            Some(v) => {
                let Some(d) = out.get_mut(..v.len()) else { return throw(env, b"p4-perf: rowAt's buffer\0") };
                d.copy_from_slice(v);
                f(v.len() as u64)
            }
        };
        num(env, n)
    }

    /// `size()`: live rows as `data` knows them.
    extern "C" fn size(env: napi_env, _info: napi_callback_info) -> napi_value {
        let n = shared().map_or(0, |sh| sh.read().size());
        num(env, f(n as u64))
    }

    /// `stats(f64s)`: the counters (see engine.rs, `C_*`), then batches
    /// committed and taken, records the store applied, calls not yet
    /// answered, and the bytes Rust holds for the rows and the judge's
    /// tables. Returns how many values.
    extern "C" fn stats(env: napi_env, info: napi_callback_info) -> napi_value {
        let (argv, argc) = args(env, info);
        let Some(a) = (argc == 1).then(|| typed(env, argv[0], FLOAT64_ARRAY, 8)).flatten() else {
            return throw(env, b"p4-perf: stats(f64s)\0");
        };
        let Some(sh) = shared() else { return throw(env, b"p4-perf: stats needs setup\0") };
        let Some([out]) = slices([a]) else { return throw(env, b"p4-perf: stats\0") };
        let mut vals: Vec<f64> = sh.c.iter().map(|x| f(x.load(Ordering::Relaxed))).collect();
        debug_assert_eq!(vals.len(), NC);
        vals.push(f(sh.committed.load(Ordering::Acquire)));
        vals.push(f(sh.taken.load(Ordering::Acquire)));
        let (applied, store_bytes) = {
            let st = sh.read();
            (st.counts().0, st.bytes_held())
        };
        vals.push(f(applied));
        let (pending, kbytes) = G.with(|g| {
            let mut gs = g.borrow_mut();
            gs.g().kernel.as_ref().map_or((0, 0), |k| (k.feeder.pending(), k.judge.bytes_held()))
        });
        vals.push(f(pending as u64));
        vals.push(f((store_bytes + kbytes) as u64));
        put_f64s(out, &vals);
        num(env, f(vals.len() as u64))
    }

    /// `versions(f64s, from)`: the log-end version of rows `from` on, as many
    /// as fit. Only when no thread runs.
    extern "C" fn versions(env: napi_env, info: napi_callback_info) -> napi_value {
        let (argv, argc) = args(env, info);
        let Some(from) = (argc == 2).then(|| whole(env, argv[1])).flatten().and_then(|n| usize::try_from(n).ok())
        else {
            return throw(env, b"p4-perf: versions(f64s, from)\0");
        };
        let Some(a) = typed(env, argv[0], FLOAT64_ARRAY, 8) else { return throw(env, b"p4-perf: versions\0") };
        let Some([out]) = slices([a]) else { return throw(env, b"p4-perf: versions\0") };
        let n = G.with(|g| {
            let mut gs = g.borrow_mut();
            let g = gs.g();
            let sh = g.shared.clone()?;
            let k = g.kernel.as_ref()?;
            let st = sh.read();
            let rows = k.judge.rows;
            let vs: Vec<f64> = (from..rows).take(out.len() / 8).map(|r| f(k.logend(&**st, r))).collect();
            put_f64s(out, &vs);
            Some(vs.len())
        });
        match n {
            Some(n) => num(env, f(n as u64)),
            None => throw(env, b"p4-perf: versions needs setup and no running thread\0"),
        }
    }

    /// `audit(on)` turns the judge's audit on (1) or off (0); `audit(f64s)`
    /// moves the entries kept so far into it. Only when no thread runs.
    extern "C" fn audit(env: napi_env, info: napi_callback_info) -> napi_value {
        let (argv, argc) = args(env, info);
        if argc != 1 {
            return throw(env, b"p4-perf: audit(on) or audit(f64s)\0");
        }
        if let Some(on) = whole(env, argv[0]) {
            let ok = G.with(|g| {
                let mut gs = g.borrow_mut();
                let k = gs.g().kernel.as_mut()?;
                k.judge.audit = (on == 1).then(Vec::new);
                Some(())
            });
            return if ok.is_some() { num(env, 0.0) } else { throw(env, b"p4-perf: audit needs setup\0") };
        }
        let Some(a) = typed(env, argv[0], FLOAT64_ARRAY, 8) else { return throw(env, b"p4-perf: audit\0") };
        let Some([out]) = slices([a]) else { return throw(env, b"p4-perf: audit\0") };
        let n = G.with(|g| {
            let mut gs = g.borrow_mut();
            let k = gs.g().kernel.as_mut()?;
            let au = k.judge.audit.as_mut()?;
            let fit = (out.len() / 32).min(au.len());
            let vals: Vec<f64> = au.drain(..fit).flat_map(|e| e.map(f)).collect();
            put_f64s(out, &vals);
            Some(fit)
        });
        match n {
            Some(n) => num(env, f(n as u64)),
            None => throw(env, b"p4-perf: audit is off or a thread runs\0"),
        }
    }

    /// `plant(kind, n)`: a planted mistake for the check. kind 1, the judge
    /// reads each row's version as last applied, not at the log end; 2, it
    /// takes JavaScript's writes without testing their guard; 3, the fold
    /// loses every n-th field write; 4, the hold lets its row's writes
    /// through; 5, reads ignore the shadow (the rows as applied, not as
    /// `data` was last told them).
    extern "C" fn plant(env: napi_env, info: napi_callback_info) -> napi_value {
        let (argv, argc) = args(env, info);
        let (Some(kind), Some(n)) = (whole(env, argv[0]), (argc == 2).then(|| whole(env, argv[1])).flatten()) else {
            return throw(env, b"p4-perf: plant(kind, n)\0");
        };
        let ok = G.with(|g| {
            let mut gs = g.borrow_mut();
            let g = gs.g();
            if kind == 3 {
                g.shared.as_ref()?.write().set_plant_skip(n);
                return Some(());
            }
            if kind == 5 {
                g.shared.as_ref()?.write().set_plant_live();
                return Some(());
            }
            let k = g.kernel.as_mut()?;
            let kind = u32::try_from(kind).ok()?;
            if kind == PLANT_APPLIED {
                k.keep_applied();
            }
            k.judge.plant = if kind <= 2 || kind == PLANT_NOHOLD { kind } else { PLANT_NONE };
            Some(())
        });
        if ok.is_none() {
            return throw(env, b"p4-perf: plant needs setup\0");
        }
        num(env, 0.0)
    }

    // ── the four forms (probes/p4-perf/values) ─────────────────────────────

    thread_local! {
        static VB: RefCell<Option<crate::vals::Bench>> = const { RefCell::new(None) };
    }

    fn u32s(b: &[u8]) -> Vec<u32> {
        b.chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
    }

    /// A path as `[count, len, name bytes, len, name bytes, ...]`.
    fn names(b: &[u8]) -> Option<Vec<&[u8]>> {
        let (&n, mut rest) = b.split_first()?;
        let mut out = Vec::with_capacity(usize::from(n));
        for _ in 0..n {
            let (&len, r) = rest.split_first()?;
            let (name, r) = r.split_at_checked(usize::from(len))?;
            out.push(name);
            rest = r;
        }
        Some(out)
    }

    /// `vload(bytes, offs)`: rows into places, row i being
    /// `bytes[offs[i]..offs[i + 1]]`. Returns how many.
    extern "C" fn vload(env: napi_env, info: napi_callback_info) -> napi_value {
        let (argv, argc) = args(env, info);
        let (true, Some(a), Some(b)) =
            (argc == 2, typed(env, argv[0], UINT8_ARRAY, 1), typed(env, argv[1], UINT32_ARRAY, 4))
        else {
            return throw(env, b"p4-perf-values: vload(bytes, offs)\0");
        };
        let Some([bytes, offs]) = slices([a, b]) else { return throw(env, b"p4-perf-values: vload\0") };
        let Some(bench) = crate::vals::Bench::load(bytes, &u32s(offs)) else {
            return throw(env, b"p4-perf-values: a row does not fit its place\0");
        };
        let n = bench.rows();
        VB.with(|v| *v.borrow_mut() = Some(bench));
        num(env, f(n as u64))
    }

    /// `vrun(spec, vals, voffs, path, order, out)`: spec is `[op, form,
    /// warm, passes, restore]`; op j acts on row `order[j]` with value
    /// `vals[voffs[j]..voffs[j + 1]]`. `out` gets ns, ops, yes, no, refused.
    extern "C" fn vrun(env: napi_env, info: napi_callback_info) -> napi_value {
        let (argv, argc) = args(env, info);
        let (true, Some(a), Some(b), Some(c), Some(d), Some(e), Some(g)) = (
            argc == 6,
            typed(env, argv[0], FLOAT64_ARRAY, 8),
            typed(env, argv[1], UINT8_ARRAY, 1),
            typed(env, argv[2], UINT32_ARRAY, 4),
            typed(env, argv[3], UINT8_ARRAY, 1),
            typed(env, argv[4], UINT32_ARRAY, 4),
            typed(env, argv[5], FLOAT64_ARRAY, 8),
        ) else {
            return throw(env, b"p4-perf-values: vrun(spec, vals, voffs, path, order, out)\0");
        };
        let Some([spec, vals, voffs, path, order, out]) = slices([a, b, c, d, e, g]) else {
            return throw(env, b"p4-perf-values: vrun's arrays overlap\0");
        };
        let sp: Vec<u32> = spec
            .chunks_exact(8)
            .map(|c| {
                let x = f64::from_le_bytes([c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7]]);
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let n = x as u32;
                n
            })
            .collect();
        let (Some(&op), Some(&form), Some(&warm), Some(&passes), Some(&restore)) =
            (sp.first(), sp.get(1), sp.get(2), sp.get(3), sp.get(4))
        else {
            return throw(env, b"p4-perf-values: vrun's spec\0");
        };
        let Some(path) = names(path) else { return throw(env, b"p4-perf-values: vrun's path\0") };
        let (voffs, order) = (u32s(voffs), u32s(order));
        let r = VB.with(|v| {
            let mut v = v.borrow_mut();
            let bench = v.as_mut()?;
            if order.iter().any(|&i| usize::try_from(i).map_or(true, |i| i >= bench.rows())) {
                return None;
            }
            bench.run(op, crate::vals::Form::of(form), vals, &voffs, &path, &order, warm, passes, restore == 1)
        });
        let Some(r) = r else {
            return throw(env, b"p4-perf-values: vrun needs vload, and rows and values that match\0");
        };
        put_f64s(out, &[f(r.ns), f(r.ops), f(r.yes), f(r.no), f(r.refused)]);
        num(env, f(r.ns))
    }

    /// `vrow(i, out)`: row i's bytes into `out`; returns the length, or -1.
    extern "C" fn vrow(env: napi_env, info: napi_callback_info) -> napi_value {
        let (argv, argc) = args(env, info);
        let (Some(i), Some(a)) = (
            (argc == 2).then(|| whole(env, argv[0])).flatten().and_then(|n| usize::try_from(n).ok()),
            typed(env, argv[1], UINT8_ARRAY, 1),
        ) else {
            return throw(env, b"p4-perf-values: vrow(i, out)\0");
        };
        let Some([out]) = slices([a]) else { return throw(env, b"p4-perf-values: vrow\0") };
        let n = VB.with(|v| {
            let v = v.borrow();
            let row = v.as_ref()?.row(i)?;
            out.get_mut(..row.len())?.copy_from_slice(row);
            Some(row.len())
        });
        num(env, n.map_or(-1.0, |n| f(n as u64)))
    }

    /// `vcheck(form, bytes, len)`: 1 when `bytes[..len]` is one value in the
    /// form's legal form, else 0.
    extern "C" fn vcheck(env: napi_env, info: napi_callback_info) -> napi_value {
        let (argv, argc) = args(env, info);
        let (true, Some(form), Some(a), Some(len)) = (
            argc == 3,
            whole(env, argv[0]).and_then(|n| u32::try_from(n).ok()),
            typed(env, argv[1], UINT8_ARRAY, 1),
            whole(env, argv[2]).and_then(|n| usize::try_from(n).ok()),
        ) else {
            return throw(env, b"p4-perf-values: vcheck(form, bytes, len)\0");
        };
        let Some([b]) = slices([a]) else { return throw(env, b"p4-perf-values: vcheck\0") };
        let Some(v) = b.get(..len) else { return throw(env, b"p4-perf-values: vcheck's len\0") };
        num(env, if crate::vals::check(v, crate::vals::Form::of(form)) { 1.0 } else { 0.0 })
    }

    /// `veq(form, a, alen, b, blen)`: 1 when the two values are equal, else 0.
    extern "C" fn veq(env: napi_env, info: napi_callback_info) -> napi_value {
        let (argv, argc) = args(env, info);
        let (true, Some(form), Some(a), Some(al), Some(b), Some(bl)) = (
            argc == 5,
            whole(env, argv[0]).and_then(|n| u32::try_from(n).ok()),
            typed(env, argv[1], UINT8_ARRAY, 1),
            whole(env, argv[2]).and_then(|n| usize::try_from(n).ok()),
            typed(env, argv[3], UINT8_ARRAY, 1),
            whole(env, argv[4]).and_then(|n| usize::try_from(n).ok()),
        ) else {
            return throw(env, b"p4-perf-values: veq(form, a, alen, b, blen)\0");
        };
        let Some([x, y]) = slices([a, b]) else { return throw(env, b"p4-perf-values: veq's arrays overlap\0") };
        let (Some(x), Some(y)) = (x.get(..al), y.get(..bl)) else {
            return throw(env, b"p4-perf-values: veq's lengths\0");
        };
        num(env, if crate::vals::equals(x, y, crate::vals::Form::of(form)) { 1.0 } else { 0.0 })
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
        define(env, exports, b"select\0", select);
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
        define(env, exports, b"dump\0", dump);
        define(env, exports, b"size\0", size);
        define(env, exports, b"stats\0", stats);
        define(env, exports, b"versions\0", versions);
        define(env, exports, b"audit\0", audit);
        define(env, exports, b"plant\0", plant);
        define(env, exports, b"vload\0", vload);
        define(env, exports, b"vrun\0", vrun);
        define(env, exports, b"vrow\0", vrow);
        define(env, exports, b"vcheck\0", vcheck);
        define(env, exports, b"veq\0", veq);
        exports
    }

    /// The N-API version the module is built against.
    #[allow(unsafe_code)] // an unmangled name is what Node looks up
    #[no_mangle]
    pub extern "C" fn node_api_module_get_api_version_v1() -> i32 {
        8
    }
}
