//! One server alone in memory (`solo::Solo`), which a test world of an
//! app's own steps from JavaScript (spec/WORLD.md 5). An instance holds one,
//! from `solo_begin` to `solo_end`, and may then hold another, which starts
//! with nothing of it. Two buffers in the module's memory carry bytes: one
//! JavaScript writes (`solo_in`) and one it reads (`solo_out`), each call's
//! last.
//!
//! A time is whole milliseconds since 1970, and a result a whole number;
//! both are below 2^53 and leave as an `f64`, exactly.
//!
//! - `solo_begin(len, lo, hi, shuffle)`: a server starts at the time `lo`,
//!   `hi`; the input holds its life's 16 bytes, then its project's name. With
//!   a `shuffle` of 1 it holds changes back on their way to a client. The
//!   next call ends it and starts one again over the same rows, the name
//!   passed over.
//! - `solo_end()`: the server and its rows are gone.
//! - `solo_run(lo, hi) -> time`: moves the world's time to that one, or to
//!   the first before it at which something waits outside, and gives it.
//! - `solo_line(kind, len) -> result`: one line call, its tape kind and its
//!   input (SHAPES 10.1, 10.4). What it filled is the output.
//! - `solo_woke() -> 0 | 1`: whether the main thread is owed a turn, said
//!   once.
//! - `solo_dial(link)`: a client's link, numbered from 1. `solo_frame(link,
//!   len)`: a frame came on it. `solo_hang_up(link)`: its client closed it.
//! - `solo_next() -> link`: what a link is owed next, 0 when none is: the
//!   output is a frame, or empty where the server closed the link.
//! - `solo_loosen() -> link`: what a link is given of what was held back, 0
//!   when nothing is; a frame, the output.
//! - `solo_journal()`: the journal so far, its bytes (SHAPES 6.3) the
//!   output.

use std::cell::RefCell;

use solo::Solo;

use crate::{hook_panics, whole};

struct One {
    solo: Option<Solo>,
    input: Vec<u8>,
    output: Vec<u8>,
}

thread_local! {
    static ONE: RefCell<One> =
        const { RefCell::new(One { solo: None, input: Vec::new(), output: Vec::new() }) };
}

/// The server, the input's first `len` bytes and the output.
fn with<T>(len: u32, f: impl FnOnce(&mut Solo, &[u8], &mut Vec<u8>) -> T) -> T {
    ONE.with_borrow_mut(|o| {
        let solo = o.solo.as_mut().expect("solo: no world begun");
        f(solo, o.input.get(..ix(len)).expect("solo: the bytes are in the input buffer"), &mut o.output)
    })
}

fn ix(n: u32) -> usize {
    usize::try_from(n).expect("a u32 fits a usize")
}

fn exact(n: u64) -> f64 {
    assert!(n < 1 << 53, "solo: {n} is past 2^53");
    // Below 2^53, the conversion is exact.
    #[allow(clippy::cast_precision_loss, clippy::as_conversions)]
    let n = n as f64;
    n
}

// Why each export below is sound: `no_mangle` gives the function a fixed
// symbol name, which is `unsafe` only because two symbols of one name would
// clash. The names here start with `solo_`, and no other symbol of the
// module does. Each function takes and returns plain numbers only; a
// pointer it returns is an address JavaScript reads or writes through its
// view of the module's memory, never one this side reads through.

/// Makes the input buffer `len` bytes long and gives its address.
// SAFETY: the name `solo_in` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn solo_in(len: u32) -> *mut u8 {
    ONE.with_borrow_mut(|o| {
        o.input.resize(ix(len), 0);
        o.input.as_mut_ptr()
    })
}

/// The output buffer's address.
// SAFETY: the name `solo_out` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn solo_out() -> *const u8 {
    ONE.with_borrow(|o| o.output.as_ptr())
}

/// The output buffer's length.
// SAFETY: the name `solo_out_len` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn solo_out_len() -> u32 {
    ONE.with_borrow(|o| u32::try_from(o.output.len()).expect("a length fits 32 bits"))
}

/// Starts the instance's one server, or ends it and starts it again.
// SAFETY: the name `solo_begin` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn solo_begin(len: u32, lo: u32, hi: u32, shuffle: u32) {
    hook_panics();
    ONE.with_borrow_mut(|o| {
        let bytes = o.input.get(..ix(len)).expect("solo: the bytes are in the input buffer");
        let (seed, project) = bytes.split_first_chunk().expect("solo: a life's 16 bytes");
        let project = std::str::from_utf8(project).expect("solo: a project's name is text");
        match &mut o.solo {
            Some(solo) => solo.again(*seed, whole(lo, hi)),
            none => *none = Some(Solo::new(project, *seed, whole(lo, hi))),
        }
        if let (1, Some(solo), Some((first, _))) = (shuffle, &mut o.solo, seed.split_first_chunk()) {
            solo.shuffle(u64::from_le_bytes(*first));
        }
    });
}

/// The server and its rows are gone.
// SAFETY: the name `solo_end` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn solo_end() {
    ONE.with_borrow_mut(|o| o.solo = None);
}

/// Moves the world's time on.
// SAFETY: the name `solo_run` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn solo_run(lo: u32, hi: u32) -> f64 {
    with(0, |s, _, _| exact(s.run(whole(lo, hi))))
}

/// One line call.
// SAFETY: the name `solo_line` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn solo_line(kind: u32, len: u32) -> f64 {
    with(len, |s, body, output| {
        let (result, filled) = s.line(u8::try_from(kind).expect("solo: a line call's kind is a byte"), body);
        output.clear();
        output.extend_from_slice(filled);
        exact(result)
    })
}

/// Whether the main thread is owed a turn.
// SAFETY: the name `solo_woke` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn solo_woke() -> u32 {
    with(0, |s, _, _| u32::from(s.woke()))
}

/// A client's link to this server.
// SAFETY: the name `solo_dial` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn solo_dial(link: u32) {
    with(0, |s, _, _| s.dial(link));
}

/// A frame came on a link.
// SAFETY: the name `solo_frame` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn solo_frame(link: u32, len: u32) {
    with(len, |s, bytes, _| s.frame(link, bytes));
}

/// A link's client closed it.
// SAFETY: the name `solo_hang_up` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn solo_hang_up(link: u32) {
    with(0, |s, _, _| s.hang_up(link));
}

/// What a link is owed next.
// SAFETY: the name `solo_next` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn solo_next() -> u32 {
    given(Solo::hand)
}

/// What a link is given of what was held back.
// SAFETY: the name `solo_loosen` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn solo_loosen() -> u32 {
    given(Solo::loosen)
}

/// The link `next` names, or 0, its frame the output.
fn given(next: impl FnOnce(&mut Solo) -> Option<(u32, Vec<u8>)>) -> u32 {
    with(0, |s, _, output| {
        let (link, bytes) = next(s).unwrap_or_default();
        *output = bytes;
        link
    })
}

/// The journal so far.
// SAFETY: the name `solo_journal` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn solo_journal() {
    with(0, |s, _, output| {
        output.clear();
        s.journal().put(output);
    });
}
