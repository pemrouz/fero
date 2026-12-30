//! The boundary with Node: Node-API, declared by hand, as probe P4
//! declared it (spec/SHELL.md 2.8). The one file of the crate that
//! names `unsafe`: blocks and impls, each a single Node-API call or one
//! raw read, and the two names Node looks up, each with its reason in a
//! `// SAFETY:` line. `tests/rules.rs` counts them against the page.
//!
//! A process may run several Node environments, the main thread's and
//! each worker's, and each that loads the addon has its own `napi_env`.
//! Every function Node calls here runs on the thread of the environment
//! that calls it, and no JavaScript of that environment runs meanwhile;
//! `gone` runs on its environment's thread as Node tears it down; and
//! `Tsfn::call` runs on any of the server's kernel threads, or on that
//! environment's thread at the end of a take, inside its call. The server
//! belongs to the environment that started it (`lib.rs`), and a call from
//! any other is refused before it touches the server.

use std::ffi::{c_char, c_void};
use std::ptr;

use io::line::Buf;

use crate::{Fault, Place};

#[allow(non_camel_case_types)]
type napi_env = *mut c_void;
#[allow(non_camel_case_types)]
type napi_value = *mut c_void;
#[allow(non_camel_case_types)]
type napi_callback_info = *mut c_void;
#[allow(non_camel_case_types)]
type napi_status = i32;
#[allow(non_camel_case_types)]
type napi_threadsafe_function = *mut c_void;
/// A function Node calls: the same calling convention as Node-API's
/// `napi_callback`, which these functions are safe to be.
type Callback = Option<extern "C" fn(napi_env, napi_callback_info) -> napi_value>;
/// A finalizer or a threadsafe function's call into JavaScript; only
/// `None` is ever passed.
type Finalize = Option<extern "C" fn(napi_env, *mut c_void, *mut c_void)>;
type CallJs = Option<extern "C" fn(napi_env, napi_value, *mut c_void, *mut c_void)>;
/// An environment's cleanup hook, Node-API's `napi_cleanup_hook`.
type Cleanup = Option<extern "C" fn(*mut c_void)>;

const OK: napi_status = 0;
/// `napi_no_external_buffers_allowed`: V8's memory sandbox refuses an
/// external buffer (7.1, risk 9).
const NO_EXTERNAL_BUFFERS: napi_status = 22;
/// `napi_uint8_array`.
const UINT8_ARRAY: i32 = 1;
/// `napi_tsfn_nonblocking`: no thread ever waits on the wake.
const TSFN_NONBLOCKING: i32 = 0;
/// `napi_tsfn_release`.
const TSFN_RELEASE: i32 = 0;

// Node's own functions, 16 of them. Node gives them when it loads the
// addon, so the library is built with them undefined.
extern "C" {
    fn napi_create_function(
        env: napi_env,
        name: *const c_char,
        length: usize,
        cb: Callback,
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
    fn napi_create_int64(env: napi_env, value: i64, result: *mut napi_value) -> napi_status;
    fn napi_get_null(env: napi_env, result: *mut napi_value) -> napi_status;
    fn napi_throw_error(env: napi_env, code: *const c_char, msg: *const c_char) -> napi_status;
    fn napi_create_string_utf8(env: napi_env, s: *const c_char, length: usize, result: *mut napi_value) -> napi_status;
    fn napi_is_arraybuffer(env: napi_env, value: napi_value, result: *mut bool) -> napi_status;
    fn napi_create_threadsafe_function(
        env: napi_env,
        func: napi_value,
        async_resource: napi_value,
        async_resource_name: napi_value,
        max_queue_size: usize,
        initial_thread_count: usize,
        thread_finalize_data: *mut c_void,
        thread_finalize_cb: Finalize,
        context: *mut c_void,
        call_js_cb: CallJs,
        result: *mut napi_threadsafe_function,
    ) -> napi_status;
    fn napi_call_threadsafe_function(func: napi_threadsafe_function, data: *mut c_void, mode: i32) -> napi_status;
    fn napi_release_threadsafe_function(func: napi_threadsafe_function, mode: i32) -> napi_status;
    fn napi_create_external_arraybuffer(
        env: napi_env,
        data: *mut c_void,
        length: usize,
        finalize_cb: Finalize,
        finalize_hint: *mut c_void,
        result: *mut napi_value,
    ) -> napi_status;
    fn napi_add_env_cleanup_hook(env: napi_env, fun: Cleanup, arg: *mut c_void) -> napi_status;
    fn napi_remove_env_cleanup_hook(env: napi_env, fun: Cleanup, arg: *mut c_void) -> napi_status;
}

/// `text` as C text: a zero byte at its end and none inside.
fn c_text(text: &str) -> Vec<u8> {
    let mut b: Vec<u8> = text.bytes().map(|c| if c == 0 { b'?' } else { c }).collect();
    b.push(0);
    b
}

/// Throws a JavaScript `Error` with `f`'s message, and its name as `code`.
#[allow(unsafe_code)] // a call into Node; the block says why it is sound
fn throw(env: napi_env, f: &Fault) -> napi_value {
    let msg = c_text(&f.message);
    let code = f.code.map(c_text);
    let code_ptr = code.as_ref().map_or(ptr::null(), |c| c.as_ptr().cast());
    // SAFETY: both texts end in a zero byte and live past the call, which
    // copies them; a null code is allowed.
    unsafe { napi_throw_error(env, code_ptr, msg.as_ptr().cast()) };
    ptr::null_mut()
}

fn thrown(env: napi_env, message: &str) -> napi_value {
    throw(env, &Fault { code: None, message: message.into() })
}

/// The call's first three arguments; `undefined` for any not given.
#[allow(unsafe_code)] // a call into Node; the block says why it is sound
fn args(env: napi_env, info: napi_callback_info) -> Option<[napi_value; 3]> {
    let mut argv = [ptr::null_mut(); 3];
    let mut argc = argv.len();
    // SAFETY: `info` is the one Node passed to this callback; `argv` has
    // room for `argc` values, and Node writes at most that many, filling
    // the rest with `undefined`.
    let st = unsafe { napi_get_cb_info(env, info, &mut argc, argv.as_mut_ptr(), ptr::null_mut(), ptr::null_mut()) };
    (st == OK).then_some(argv)
}

/// A `Uint8Array` argument, as the take room itself or as bytes apart
/// from it.
enum Arg<'a> {
    Room,
    Own(&'a mut [u8]),
}

/// Runs `f` over the bytes of `v`, a `Uint8Array`: the take room itself
/// when it is a view of the whole room; else its own bytes, refused when
/// they overlap the room or lie in a `SharedArrayBuffer`. `None` when `v`
/// is no `Uint8Array`.
#[allow(unsafe_code)] // calls into Node; each block says why it is sound
fn bytes<R>(env: napi_env, v: napi_value, f: impl FnOnce(Arg<'_>) -> R) -> Option<Result<R, &'static str>> {
    let mut kind = -1;
    let mut len = 0usize;
    let mut data: *mut c_void = ptr::null_mut();
    let mut buffer: napi_value = ptr::null_mut();
    // SAFETY: every out-pointer is a local; Node checks that `v` is a
    // typed array and fails otherwise.
    let st = unsafe { napi_get_typedarray_info(env, v, &mut kind, &mut len, &mut data, &mut buffer, ptr::null_mut()) };
    if st != OK || kind != UINT8_ARRAY {
        return None;
    }
    let mut plain = false;
    // SAFETY: `buffer` is the array's buffer, which Node gave just above;
    // `plain` is a local Node writes one bool into.
    let st = unsafe { napi_is_arraybuffer(env, buffer, &mut plain) };
    if st != OK || !plain {
        // A `SharedArrayBuffer`: another thread may write it during the
        // call.
        return Some(Err("a Uint8Array over a SharedArrayBuffer, which another thread may write during the call"));
    }
    match crate::place(data.addr(), len, crate::room_at()) {
        Place::Room => return Some(Ok(f(Arg::Room))),
        Place::Inside => return Some(Err("a buffer over part of the take room, not the whole of it")),
        Place::Apart => {}
    }
    if len == 0 || data.is_null() {
        return Some(Ok(f(Arg::Own(&mut []))));
    }
    // SAFETY: Node says `data` points at the array's first byte, with
    // `len` bytes after it. The array is an argument of this call, so it
    // stays alive and in place until the call returns, and the slice does
    // not leave `f`. Nothing else reads or writes the bytes while `f` holds
    // them: they lie in a plain `ArrayBuffer` (checked above), which only
    // this environment's thread reaches, and no JavaScript runs there
    // during the call; `io` fills them on this thread alone, inside the
    // call, and hands no kernel thread a pointer to them; and they lie
    // apart from the take room (checked above), which `io` may write.
    let b = unsafe { std::slice::from_raw_parts_mut(data.cast::<u8>(), len) };
    Some(Ok(f(Arg::Own(b))))
}

/// A line call's kind: a JavaScript number as Node holds it, which
/// `crate::kind_of` takes only when it is a whole number from 0 to 255.
#[allow(unsafe_code)] // a call into Node; the block says why it is sound
fn kind(env: napi_env, v: napi_value) -> Option<u8> {
    let mut out = 0f64;
    // SAFETY: `out` is a local; Node checks that `v` is a number.
    let st = unsafe { napi_get_value_double(env, v, &mut out) };
    if st == OK {
        crate::kind_of(out)
    } else {
        None
    }
}

/// A JavaScript number, `n` below 2^53.
#[allow(unsafe_code)] // a call into Node; the block says why it is sound
fn number(env: napi_env, n: u64) -> napi_value {
    let Ok(n) = i64::try_from(n) else { return thrown(env, "fero: a result past 2^63") };
    let mut out = ptr::null_mut();
    // SAFETY: `out` is a local Node writes one value into.
    let st = unsafe { napi_create_int64(env, n, &mut out) };
    if st != OK {
        return thrown(env, "fero: could not make a number");
    }
    out
}

/// JavaScript's `null`.
#[allow(unsafe_code)] // a call into Node; the block says why it is sound
fn null(env: napi_env) -> napi_value {
    let mut out = ptr::null_mut();
    // SAFETY: `out` is a local Node writes one value into.
    let st = unsafe { napi_get_null(env, &mut out) };
    if st != OK {
        return thrown(env, "fero: could not make null");
    }
    out
}

/// A JavaScript string of `t`.
#[allow(unsafe_code)] // a call into Node; the block says why it is sound
fn text(env: napi_env, t: &str) -> Option<napi_value> {
    let mut out = ptr::null_mut();
    // SAFETY: `t` is valid for its length, and Node copies it; `out` is a
    // local Node writes one value into.
    let st = unsafe { napi_create_string_utf8(env, t.as_ptr().cast(), t.len(), &mut out) };
    (st == OK).then_some(out)
}

/// The JavaScript function that wakes the main thread, called by the
/// server's kernel threads through `io`'s wake hook.
#[derive(Clone, Copy, Debug)]
struct Tsfn(napi_threadsafe_function);

// SAFETY: Node's documentation says napi_call_threadsafe_function and
// napi_release_threadsafe_function may be called from any thread. The
// handle is only a pointer Node gave. What it points at lives until it is
// released or its environment is torn down, and neither comes while a
// thread holds it to call: its callers are the server's kernel threads,
// every one of them, and this environment's thread inside a take; it is
// released only after every kernel thread has ended, joined (by `stop` or
// `gone`, or by a start that failed before one began), and never inside a
// take; and the environment's cleanup hook, `gone`, stops the server and
// releases it before Node frees it.
#[allow(unsafe_code)]
unsafe impl Send for Tsfn {}

impl Tsfn {
    #[allow(unsafe_code)] // a call into Node; the block says why it is sound
    fn call(self) {
        // SAFETY: the handle is live: it is released only after every
        // kernel thread has ended and outside any take, its only callers,
        // and its environment's cleanup hook (`gone`) ends those threads
        // and releases it before Node frees it, since Node runs an
        // environment's hooks newest first and the hook is added after the
        // function is made. Threads may call it at once. A null data pointer is
        // allowed with no call_js callback, and Node then calls the
        // function with no arguments. A full queue cannot be: its size is
        // unbounded, and a nonblocking call never waits.
        unsafe { napi_call_threadsafe_function(self.0, ptr::null_mut(), TSFN_NONBLOCKING) };
    }

    #[allow(unsafe_code)] // a call into Node; the block says why it is sound
    fn release(self) {
        // SAFETY: called once a handle, after every kernel thread that
        // called it has ended, and before its environment is torn down: by `stop`
        // or a failed start on that environment's thread, or by its
        // cleanup hook (`gone`), which Node runs before the function's own.
        unsafe { napi_release_threadsafe_function(self.0, TSFN_RELEASE) };
    }
}

/// The wake: a threadsafe function over `f`, a JavaScript function, with
/// an unbounded queue and a thread count of 1: the server's one hold on
/// it, let go once, after every kernel thread has ended.
#[allow(unsafe_code)] // calls into Node; each block says why it is sound
fn wake_of(env: napi_env, f: napi_value) -> Option<Tsfn> {
    let name = text(env, "fero-wake")?;
    let mut t = ptr::null_mut();
    // SAFETY: `f` is the call's argument (Node checks that it is a
    // function); the name is the string made above; no finalizer, no
    // context and no call_js callback, so Node calls the function with no
    // arguments; a queue size of 0 is no bound; `t` is a local.
    let st = unsafe {
        napi_create_threadsafe_function(
            env,
            f,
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
    (st == OK).then_some(Tsfn(t))
}

/// One external `ArrayBuffer` over the take room, or `null` when V8
/// refuses it (7.1, risk 9).
#[allow(unsafe_code)] // a call into Node; the block says why it is sound
fn room_of(env: napi_env, at: *mut u8, len: usize) -> napi_value {
    let mut out = ptr::null_mut();
    // SAFETY: `at` and `len` are the take room's, one for the process,
    // whose memory is kept and never freed (`io::line`, `Room::kept`), so
    // the buffer never outlives it and needs no finalizer. Rust holds those
    // bytes as a `&'static mut [u8]` while JavaScript reads and writes them
    // through this buffer. That holds because no Rust code touches them
    // while JavaScript can: this is the process's one view of them (`room`
    // gives it once), on this environment's thread, and Rust writes them
    // only inside a call from the environment that owns the server: under
    // `group` the line's hub, on this thread; under `one` the one kernel
    // thread, which has them while this thread waits inside that call.
    let st = unsafe { napi_create_external_arraybuffer(env, at.cast(), len, None, ptr::null_mut(), &mut out) };
    match st {
        OK => out,
        NO_EXTERNAL_BUFFERS => null(env),
        _ => thrown(env, "fero: could not make the take room's buffer"),
    }
}

/// Adds `env`'s cleanup hook, `gone`, or takes it away: whether Node did.
#[allow(unsafe_code)] // calls into Node; each block says why it is sound
fn hook(env: napi_env, add: bool) -> bool {
    let st = if add {
        // SAFETY: `gone` has the signature Node calls a hook with, and its
        // argument is `env` itself, which it reads only as a number. A start
        // adds it only after it began a server for this env, and a stop or
        // the hook's own run comes before the next start, so Node never
        // holds the same hook twice.
        unsafe { napi_add_env_cleanup_hook(env, Some(gone), env) }
    } else {
        // SAFETY: the same function and argument as the add, which this
        // env's start made; Node removes it, or finds none and does nothing.
        unsafe { napi_remove_env_cleanup_hook(env, Some(gone), env) }
    };
    st == OK
}

/// `env`'s cleanup hook: Node runs it as it tears the environment down (a
/// worker that ends or is ended), before it frees the wake. Its server,
/// if it runs one, is stopped, then its wake let go.
extern "C" fn gone(env: *mut c_void) {
    crate::gone(env.addr());
}

/// `start(settings, wake)`.
extern "C" fn start(env: napi_env, info: napi_callback_info) -> napi_value {
    let Some(argv) = args(env, info) else { return thrown(env, "fero: start(settings, wake)") };
    let settings = match bytes(env, argv[0], |a| match a {
        Arg::Own(b) => Some(b.to_vec()),
        Arg::Room => None,
    }) {
        Some(Ok(Some(s))) => s,
        Some(Err(why)) => return thrown(env, &format!("fero: start's settings refused: {why}")),
        _ => return thrown(env, "fero: start's settings are a Uint8Array of their own"),
    };
    let Some(t) = wake_of(env, argv[1]) else { return thrown(env, "fero: start's wake is a function") };
    match crate::start(env.addr(), &settings, Box::new(move || t.call()), Box::new(move || t.release())) {
        // After the wake is made, so Node runs this hook before the wake's own.
        Ok(()) if hook(env, true) => ptr::null_mut(),
        Ok(()) => {
            // With no hook the server could outlive this env: stopped, and
            // its wake let go.
            let _ = crate::stop(env.addr());
            thrown(env, "fero: the server is stopped: Node could not add this environment's cleanup hook")
        }
        Err(f) => {
            // No kernel thread was given it, so none calls it.
            t.release();
            throw(env, &f)
        }
    }
}

/// `step(kind, input, buf)`: `LineStep`.
extern "C" fn step(env: napi_env, info: napi_callback_info) -> napi_value {
    let Some(argv) = args(env, info) else { return thrown(env, "fero: step(kind, input, buf)") };
    let Some(k) = kind(env, argv[0]) else {
        return thrown(env, "fero: a line call's kind is a whole number from 0 to 255");
    };
    // The input is copied, so it never stands beside the buffer's bytes.
    let input = match bytes(env, argv[1], |a| match a {
        Arg::Own(b) => Some(b.to_vec()),
        Arg::Room => None,
    }) {
        Some(Ok(Some(i))) => i,
        Some(Err(why)) => return thrown(env, &format!("fero: a line call refused: {why}")),
        _ => return thrown(env, "fero: a line call's input is a Uint8Array of its own"),
    };
    // A buffer that is no Uint8Array is none: `io` refuses a call that
    // fills one without it.
    let me = env.addr();
    let got = match bytes(env, argv[2], |a| match a {
        Arg::Room => crate::step(me, k, &input, Buf::Room),
        Arg::Own(b) => crate::step(me, k, &input, Buf::Own(b)),
    }) {
        None => crate::step(me, k, &input, Buf::None),
        Some(Ok(r)) => r,
        Some(Err(why)) => return thrown(env, &format!("fero: a line call refused: {why}")),
    };
    match got {
        Ok(n) => number(env, n),
        Err(f) => throw(env, &f),
    }
}

/// `room()`: the take room's one view, the first time the process asks;
/// `null` after.
extern "C" fn room(env: napi_env, _info: napi_callback_info) -> napi_value {
    match crate::room(env.addr()) {
        Ok(Some((at, len))) => room_of(env, at, len),
        Ok(None) => null(env),
        Err(f) => throw(env, &f),
    }
}

/// `why(name)`: why the open of the table whose name `name` holds, a
/// `Uint8Array` of UTF-8, waits; `null` when `io` knows nothing.
extern "C" fn why(env: napi_env, info: napi_callback_info) -> napi_value {
    let named = args(env, info).and_then(|argv| {
        bytes(env, argv[0], |a| match a {
            Arg::Own(b) => Some(b.to_vec()),
            Arg::Room => None,
        })
    });
    let Some(Ok(Some(name))) = named else { return thrown(env, "fero: why's name is a Uint8Array of its own") };
    match crate::why(env.addr(), &name) {
        Ok(Some(t)) => text(env, &t).unwrap_or_else(|| thrown(env, "fero: could not make a string")),
        Ok(None) => null(env),
        Err(f) => throw(env, &f),
    }
}

/// `stop()`: the server stopped, then its wake let go, then this env's
/// cleanup hook taken away.
extern "C" fn stop(env: napi_env, _info: napi_callback_info) -> napi_value {
    match crate::stop(env.addr()) {
        Ok(_) => {
            hook(env, false);
            ptr::null_mut()
        }
        Err(f) => throw(env, &f),
    }
}

/// Puts `cb` on `exports` as `name`.
#[allow(unsafe_code)] // calls into Node; each block says why it is sound
fn define(
    env: napi_env,
    exports: napi_value,
    name: &'static [u8],
    cb: extern "C" fn(napi_env, napi_callback_info) -> napi_value,
) {
    let mut f = ptr::null_mut();
    // SAFETY: `name` ends in a zero byte and `cb` has the signature Node
    // calls; `f` is a local Node writes the new function into.
    let st =
        unsafe { napi_create_function(env, name.as_ptr().cast(), name.len() - 1, Some(cb), ptr::null_mut(), &mut f) };
    if st == OK {
        // SAFETY: `exports` is the object Node passed in; `name` ends in a
        // zero byte; `f` is the function made above.
        unsafe { napi_set_named_property(env, exports, name.as_ptr().cast(), f) };
    }
}

// SAFETY: Node finds the module's start by this exact name, and calls it
// each time an environment loads the addon, on that environment's thread,
// with the env and exports of that load; the body makes only the five
// functions.
#[allow(unsafe_code)]
#[no_mangle]
pub extern "C" fn napi_register_module_v1(env: napi_env, exports: napi_value) -> napi_value {
    define(env, exports, b"start\0", start);
    define(env, exports, b"step\0", step);
    define(env, exports, b"room\0", room);
    define(env, exports, b"why\0", why);
    define(env, exports, b"stop\0", stop);
    exports
}

// SAFETY: Node reads the Node-API version the module is built against by
// this exact name; it returns a constant and touches nothing.
#[allow(unsafe_code)]
#[no_mangle]
pub extern "C" fn node_api_module_get_api_version_v1() -> i32 {
    8
}
