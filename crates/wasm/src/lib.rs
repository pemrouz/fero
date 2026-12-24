//! The simulator as a WASM module, for Node.
//!
//! One instance is made once and used for every seed. The world resets
//! inside it. Messages between the simulated servers stay on this side.
//!
//! The ABI is plain numbers and views of bytes. A 64-bit number crosses as
//! two 32-bit halves, low half first.
//!
//! It imports nothing. A monitor that fails panics and the call traps;
//! `panic_ptr()` and `panic_len()` then give the message, as UTF-8.
//!
//! The runs that hold the kernel to the plain model (`sim::beside`), so the
//! native and the WASM builds can be compared with the kernel inside:
//! - `beside_seed(kind, seed_lo, seed_hi) -> steps`: runs one seed of the
//!   kind at index `kind` of `KINDS`. Where the two part it panics and the
//!   call traps; the panic exports above give the message. After a trap the
//!   instance is spent: make a new one.
//! - `beside_hash_lo()`, `beside_hash_hi()`: the last seed's hash.
//!
//! With these, a seed's line is the one `sim-run beside` prints:
//! `<kind> <seed> <steps> <hash as 16 hex digits>`.
//!
//! The full-stack world (the server's design, 2.1), the world
//! `world/run.ts` drives through its outside steps: the exports named
//! `full_`, in [`full`]; the replay of a trace and the fault seed's dial,
//! in [`replay`]; and the views of a replayed life, in [`views`].
//!
//! `unsafe` here is only what an export needs. Each use says why it is
//! sound.

mod full;
mod replay;
mod views;

use sim::beside::{run, Seen, With, KINDS};
use std::cell::{Cell, RefCell};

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
    /// The hash of the last seed run beside the plain model.
    static BESIDE_HASH: Cell<u64> = const { Cell::new(0) };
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
// clash. The names here start with `panic_` or `beside_`, and no other symbol
// of the module does. Each function takes and returns plain numbers only.

/// Runs one seed of the kind at index `kind` of `KINDS`. Returns its steps.
// SAFETY: the name `beside_seed` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn beside_seed(kind: u32, seed_lo: u32, seed_hi: u32) -> u32 {
    hook_panics();
    let i = usize::try_from(kind).expect("an index fits");
    let kind = KINDS.get(i).expect("the index of a kind");
    BESIDE_HASH.set(run(kind, whole(seed_lo, seed_hi), With::default(), &mut Seen::default()));
    kind.steps
}

/// The low half of the last seed's hash.
// SAFETY: the name `beside_hash_lo` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn beside_hash_lo() -> u32 {
    halves(BESIDE_HASH.get()).0
}

/// The high half of the last seed's hash.
// SAFETY: the name `beside_hash_hi` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn beside_hash_hi() -> u32 {
    halves(BESIDE_HASH.get()).1
}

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
