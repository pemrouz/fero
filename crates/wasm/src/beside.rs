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

use std::cell::Cell;

use sim::beside::{run, Seen, KINDS};

use crate::{halves, hook_panics, whole};

thread_local! {
    /// The hash of the last seed run beside the plain model.
    static BESIDE_HASH: Cell<u64> = const { Cell::new(0) };
}

// Why each export below is sound: `no_mangle` gives the function a fixed
// symbol name, which is `unsafe` only because two symbols of one name would
// clash. The names here start with `beside_`, and no other symbol of the
// module does. Each function takes and returns plain numbers only.

/// Runs one seed of the kind at index `kind` of `KINDS`. Returns its steps.
// SAFETY: the name `beside_seed` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn beside_seed(kind: u32, seed_lo: u32, seed_hi: u32) -> u32 {
    hook_panics();
    let i = usize::try_from(kind).expect("an index fits");
    let kind = KINDS.get(i).expect("the index of a kind");
    BESIDE_HASH.set(run(kind, whole(seed_lo, seed_hi), None, &mut Seen::default()));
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
