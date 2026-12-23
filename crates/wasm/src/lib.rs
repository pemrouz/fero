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
//! The leader-path world on the kernel's path, so the native and the WASM
//! builds can be compared with the kernel inside:
//! - `lead_seed(config, seed_lo, seed_hi) -> events`: runs one seed of the
//!   writes-only reading of `kag-c0` on the kernel's path, at the page's
//!   heal, in configuration `config`, an index into `sim::lead::Config::ALL`
//!   (0 `base` to 7 `listen`). One world a configuration is kept and reset
//!   for each seed, as `sim-run lead-sweep` keeps one. A monitor that fails
//!   panics and the call traps; the panic exports above give the message.
//!   After a trap the instance is spent: make a new one.
//! - `lead_hash_lo()`, `lead_hash_hi()`: the last seed's trace hash.
//! - `lead_heal()`: the calm ticks the last seed's heal took.
//!
//! With these, a seed's line is the one `sim-run lead-sweep` prints:
//! `<config> <seed> <events> <hash as 16 hex digits> <heal>`.
//!
//! The full-stack world (the server's design, 2.1), the world
//! `world/run.ts` drives through its outside steps: the exports named
//! `full_`, in [`full`]; the replay of a trace and the fault seed's dial,
//! in [`replay`]; and the sent view of a replayed life, in [`sent`].
//!
//! `unsafe` here is only what an export needs. Each use says why it is
//! sound.

mod calls;
mod full;
mod replay;
mod sent;

use sim::exec::{Exec, Outcome};
use sim::lead::{run_lead_seed, Config, LeadWorld};
use sim::lead_kernel::{KernelPath, BUILT};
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
    /// The leader-path world on the kernel's path, and the index of the
    /// configuration it was made for.
    static LEAD: RefCell<Option<(u32, Exec<LeadWorld<KernelPath>>)>> = const { RefCell::new(None) };
    /// The last leader-path seed: its outcome and the calm ticks its heal
    /// took.
    static LEAD_LAST: Cell<(Outcome, u64)> = const { Cell::new((Outcome { events: 0, hash: 0 }, 0)) };
}

/// The writes-only reading's configuration at index `config` of
/// `Config::ALL`, at the page's heal.
fn lead_config(config: u32) -> Config {
    let i = usize::try_from(config).expect("an index fits");
    let name = Config::ALL.get(i).expect("a configuration index is below 8");
    let c = Config::named(name).expect("every name of Config::ALL is a configuration");
    Config { heal_ticks: Config::BASE.heal_ticks, writes_only: true, ..c }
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
// clash. The names here start with `panic_` or `lead_`, and no other symbol of
// the module does. Each function takes and returns plain numbers only.

/// Runs one writes-only seed of `kag-c0` on the kernel's path, in the
/// configuration at index `config` of `Config::ALL`. Returns the number of
/// events.
// SAFETY: the name `lead_seed` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn lead_seed(config: u32, seed_lo: u32, seed_hi: u32) -> u32 {
    hook_panics();
    let o = LEAD.with_borrow_mut(|lead| {
        if lead.as_ref().is_none_or(|(c, _)| *c != config) {
            *lead = Some((config, Exec::new(LeadWorld::<KernelPath>::new(lead_config(config), BUILT))));
        }
        let (_, exec) = lead.as_mut().expect("made above");
        let o = run_lead_seed(exec, whole(seed_lo, seed_hi));
        (o, exec.world().counters.heal)
    });
    LEAD_LAST.set(o);
    u32::try_from(o.0.events).expect("the event count fits 32 bits")
}

/// The low half of the last leader-path seed's trace hash.
// SAFETY: the name `lead_hash_lo` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn lead_hash_lo() -> u32 {
    halves(LEAD_LAST.get().0.hash).0
}

/// The high half of the last leader-path seed's trace hash.
// SAFETY: the name `lead_hash_hi` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn lead_hash_hi() -> u32 {
    halves(LEAD_LAST.get().0.hash).1
}

/// The calm ticks the last leader-path seed's heal took.
// SAFETY: the name `lead_heal` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn lead_heal() -> u32 {
    u32::try_from(LEAD_LAST.get().1).expect("a heal's ticks fit 32 bits")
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
