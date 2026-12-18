//! The boundary with Node: Node-API, declared by hand, as probes P4 and
//! P4-perf declare it (spec/SHELL.md 2.8, "As built at H8", pick 8). The
//! one file of the crate that names `unsafe`: 15 blocks and impls, each a
//! single Node-API call or one raw read, and the two names Node looks up,
//! 17 in all, each with its reason in a `// SAFETY:` line. `tests/rules.rs`
//! counts them against the page.
//!
//! Every function here runs on the JavaScript thread that loaded the
//! addon, but `Tsfn::call`, which the kernel thread makes and Node allows
//! from any thread. No JavaScript runs while one of these functions does,
//! so the bytes of an argument stay where they are until it returns.

use std::ffi::{c_char, c_void};
use std::ptr;
use std::sync::{Mutex, PoisonError};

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

const OK: napi_status = 0;
/// `napi_no_external_buffers_allowed`: V8's memory sandbox refuses an
/// external buffer (7.1, risk 9).
const NO_EXTERNAL_BUFFERS: napi_status = 22;
/// `napi_uint8_array`.
const UINT8_ARRAY: i32 = 1;
/// `napi_tsfn_nonblocking`: the kernel thread never waits on the wake.
const TSFN_NONBLOCKING: i32 = 0;
/// `napi_tsfn_release`.
const TSFN_RELEASE: i32 = 0;

// Node's own functions, 13 of them. Node gives them when it loads the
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
    fn napi_get_value_uint32(env: napi_env, value: napi_value, result: *mut u32) -> napi_status;
    fn napi_create_int64(env: napi_env, value: i64, result: *mut napi_value) -> napi_status;
    fn napi_get_null(env: napi_env, result: *mut napi_value) -> napi_status;
    fn napi_throw_error(env: napi_env, code: *const c_char, msg: *const c_char) -> napi_status;
    fn napi_create_string_utf8(env: napi_env, s: *const c_char, length: usize, result: *mut napi_value) -> napi_status;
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
/// they overlap the room. `None` when `v` is no `Uint8Array`.
#[allow(unsafe_code)] // calls into Node; each block says why it is sound
fn bytes<R>(env: napi_env, v: napi_value, f: impl FnOnce(Arg<'_>) -> R) -> Option<Result<R, &'static str>> {
    let mut kind = -1;
    let mut len = 0usize;
    let mut data: *mut c_void = ptr::null_mut();
    // SAFETY: every out-pointer is a local; Node checks that `v` is a
    // typed array and fails otherwise.
    let st =
        unsafe { napi_get_typedarray_info(env, v, &mut kind, &mut len, &mut data, ptr::null_mut(), ptr::null_mut()) };
    if st != OK || kind != UINT8_ARRAY {
        return None;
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
    // not leave `f`. No JavaScript runs during the call, and the bytes lie
    // apart from the take room (checked above), so nothing else reads or
    // writes them while `f` holds them.
    let b = unsafe { std::slice::from_raw_parts_mut(data.cast::<u8>(), len) };
    Some(Ok(f(Arg::Own(b))))
}

/// A whole number below 2^32.
#[allow(unsafe_code)] // a call into Node; the block says why it is sound
fn kind(env: napi_env, v: napi_value) -> Option<u32> {
    let mut out = 0u32;
    // SAFETY: `out` is a local; Node checks that `v` is a number.
    let st = unsafe { napi_get_value_uint32(env, v, &mut out) };
    (st == OK).then_some(out)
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

/// The JavaScript function the kernel thread wakes the main thread with.
#[derive(Clone, Copy, Debug)]
struct Tsfn(napi_threadsafe_function);

// SAFETY: Node's documentation says napi_call_threadsafe_function may be
// called from any thread. The handle is only a pointer Node gave, and it
// is released on the JavaScript thread only after the kernel thread that
// calls it has ended (`stop`, or a start that failed before it began).
#[allow(unsafe_code)]
unsafe impl Send for Tsfn {}

impl Tsfn {
    #[allow(unsafe_code)] // a call into Node; the block says why it is sound
    fn call(self) {
        // SAFETY: the handle is live until `release`, which comes only
        // after the kernel thread, the one caller, has ended; a null data
        // pointer is allowed with no call_js callback, and Node then calls
        // the function with no arguments. A full queue cannot be: its size
        // is unbounded, and a nonblocking call never waits.
        unsafe { napi_call_threadsafe_function(self.0, ptr::null_mut(), TSFN_NONBLOCKING) };
    }

    #[allow(unsafe_code)] // a call into Node; the block says why it is sound
    fn release(self) {
        // SAFETY: called once a handle, on the JavaScript thread, after
        // the only thread that called it has ended.
        unsafe { napi_release_threadsafe_function(self.0, TSFN_RELEASE) };
    }
}

/// The wake: a threadsafe function over `f`, a JavaScript function, with
/// an unbounded queue and one thread, the kernel thread.
#[allow(unsafe_code)] // calls into Node; each block says why it is sound
fn wake_of(env: napi_env, f: napi_value) -> Option<Tsfn> {
    let label = b"fero-wake";
    let mut name = ptr::null_mut();
    // SAFETY: `label` is valid for its length; `name` is a local.
    let st = unsafe { napi_create_string_utf8(env, label.as_ptr().cast(), label.len(), &mut name) };
    if st != OK {
        return None;
    }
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
    // SAFETY: `at` and `len` are the take room's, whose memory is kept for
    // the whole process and never freed (`io::room::Room::kept`), so the
    // buffer never outlives it and needs no finalizer. JavaScript reads it
    // only on this thread between calls; the kernel thread writes it only
    // while this thread waits inside the call that lent it.
    let st = unsafe { napi_create_external_arraybuffer(env, at.cast(), len, None, ptr::null_mut(), &mut out) };
    match st {
        OK => out,
        NO_EXTERNAL_BUFFERS => null(env),
        _ => thrown(env, "fero: could not make the take room's buffer"),
    }
}

/// The wake of the server running, let go at its stop.
static WAKE: Mutex<Option<Tsfn>> = Mutex::new(None);

/// `start(settings, wake)`.
extern "C" fn start(env: napi_env, info: napi_callback_info) -> napi_value {
    let Some(argv) = args(env, info) else { return thrown(env, "fero: start(settings, wake)") };
    let settings = match bytes(env, argv[0], |a| match a {
        Arg::Own(b) => Some(b.to_vec()),
        Arg::Room => None,
    }) {
        Some(Ok(Some(s))) => s,
        _ => return thrown(env, "fero: start's settings are a Uint8Array of their own"),
    };
    let Some(t) = wake_of(env, argv[1]) else { return thrown(env, "fero: start's wake is a function") };
    match crate::start(&settings, Box::new(move || t.call())) {
        Ok(()) => {
            *WAKE.lock().unwrap_or_else(PoisonError::into_inner) = Some(t);
            ptr::null_mut()
        }
        Err(f) => {
            // No kernel thread began, so none calls it.
            t.release();
            throw(env, &f)
        }
    }
}

/// `step(kind, input, buf)`: `LineStep`.
extern "C" fn step(env: napi_env, info: napi_callback_info) -> napi_value {
    let Some(argv) = args(env, info) else { return thrown(env, "fero: step(kind, input, buf)") };
    let Some(k) = kind(env, argv[0]) else { return thrown(env, "fero: a line call's kind is a number") };
    // The input is copied, so it never stands beside the buffer's bytes.
    let input = match bytes(env, argv[1], |a| match a {
        Arg::Own(b) => Some(b.to_vec()),
        Arg::Room => None,
    }) {
        Some(Ok(Some(i))) => i,
        _ => return thrown(env, "fero: a line call's input is a Uint8Array of its own"),
    };
    // A buffer that is no Uint8Array is none: `io` refuses a call that
    // fills one without it.
    let got = match bytes(env, argv[2], |a| match a {
        Arg::Room => crate::step(k, &input, Buf::Room),
        Arg::Own(b) => crate::step(k, &input, Buf::Own(b)),
    }) {
        None => crate::step(k, &input, Buf::None),
        Some(Ok(r)) => r,
        Some(Err(why)) => return thrown(env, &format!("fero: a line call refused: {why}")),
    };
    match got {
        Ok(n) => number(env, n),
        Err(f) => throw(env, &f),
    }
}

/// `room()`.
extern "C" fn room(env: napi_env, _info: napi_callback_info) -> napi_value {
    match crate::room() {
        Ok((at, len)) => room_of(env, at, len),
        Err(f) => throw(env, &f),
    }
}

/// `stop()`: the server stopped, then its wake let go.
extern "C" fn stop(env: napi_env, _info: napi_callback_info) -> napi_value {
    let r = crate::stop();
    if let Some(t) = WAKE.lock().unwrap_or_else(PoisonError::into_inner).take() {
        t.release();
    }
    match r {
        Ok(_) => ptr::null_mut(),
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
// once, on the thread that loads the addon, with its own env and exports;
// the body makes only the four functions.
#[allow(unsafe_code)]
#[no_mangle]
pub extern "C" fn napi_register_module_v1(env: napi_env, exports: napi_value) -> napi_value {
    define(env, exports, b"start\0", start);
    define(env, exports, b"step\0", step);
    define(env, exports, b"room\0", room);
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
