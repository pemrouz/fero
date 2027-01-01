//! What runs as a WASM module, for Node: two builds of one crate, since the
//! one place that holds `unsafe` for JavaScript's sake stays one.
//!
//! - The feature `sim`, on by default: the simulator, which tests fero and
//!   never ships. One instance is made once and used for every seed; the
//!   world resets inside it, and messages between the simulated servers stay
//!   on this side. Its exports: the runs beside the plain model, in
//!   [`beside`]; the full-stack world (the server's design, 2.1), the world
//!   `world/run.ts` drives through its outside steps, those named `full_`,
//!   in [`full`]; the replay of a trace and the fault seed's dial, in
//!   [`replay`]; and the views of a replayed life, in [`views`].
//! - The feature `solo`: one server alone for an app's own tests
//!   (spec/WORLD.md 5), which ships. An instance holds one server at a time.
//!   Its exports are named `solo_`, in [`solo`].
//!
//! The ABI is plain numbers and views of bytes. A 64-bit number crosses as
//! two 32-bit halves, low half first.
//!
//! It imports nothing. What fails panics and the call traps; `panic_ptr()`
//! and `panic_len()` then give the message, as UTF-8, and the instance is
//! spent: make a new one.
//!
//! `unsafe` here is only what an export needs. Each use says why it is
//! sound.

#[cfg(feature = "sim")]
mod beside;
#[cfg(feature = "sim")]
mod full;
#[cfg(feature = "sim")]
mod replay;
#[cfg(feature = "solo")]
mod solo;
#[cfg(feature = "sim")]
mod views;

use std::cell::{Cell, RefCell};

#[cfg(feature = "sim")]
fn halves(v: u64) -> (u32, u32) {
    let b = v.to_le_bytes();
    (u32::from_le_bytes([b[0], b[1], b[2], b[3]]), u32::from_le_bytes([b[4], b[5], b[6], b[7]]))
}

fn whole(lo: u32, hi: u32) -> u64 {
    (u64::from(hi) << 32) | u64::from(lo)
}

thread_local! {
    /// The message of the last panic.
    static PANIC: RefCell<String> = const { RefCell::new(String::new()) };
    static HOOKED: Cell<bool> = const { Cell::new(false) };
}

/// Keeps a panic's message where JavaScript can read it after the trap.
fn hook_panics() {
    if !HOOKED.replace(true) {
        std::panic::set_hook(Box::new(|info| {
            let text = info.to_string();
            PANIC.with(|p| {
                if let Ok(mut p) = p.try_borrow_mut() {
                    *p = text;
                }
            });
        }));
    }
}

// Why each export below is sound: `no_mangle` gives the function a fixed
// symbol name, which is `unsafe` only because two symbols of one name would
// clash. The names here start with `panic_`, and no other symbol of the
// module does. Each function returns a plain number only.

/// Where the last panic's message starts.
// SAFETY: the name `panic_ptr` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn panic_ptr() -> *const u8 {
    PANIC.with_borrow(|p| p.as_ptr())
}

/// How many bytes the last panic's message has.
// SAFETY: the name `panic_len` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn panic_len() -> u32 {
    PANIC.with_borrow(|p| u32::try_from(p.len()).expect("a message fits 32 bits"))
}
