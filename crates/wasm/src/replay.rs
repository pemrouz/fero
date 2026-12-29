//! The replay's exports (spec/RECORDER.md 2.7): the replay of one server's
//! tapes, and the fault seed's dial. Beside `full.rs`'s exports, on its
//! buffers.
//!
//! - `full_replay(config, seed_lo, seed_hi, server, every, ring_cap,
//!   threads, first, lives, len) -> len` replays the input buffer's first
//!   `len` bytes, in `full_trace`'s layout: `lives` lives, each its kernel
//!   threads' tapes, the first of life `first`, then the server's journal,
//!   of a run under the setting `threads` (`full_threads`'s number).
//!   Node is made as the world makes it for configuration `config` (its
//!   index in `FullConfig::ALL`: its cluster and its `flow` dials), the run
//!   seed, `server` and each life, with `flow`'s ring cap `ring_cap` unless
//!   that is 0; the rule switched off is the instance's (`rule_off`). 0 when
//!   every life replays the same, the inputs replayed, a `u64`, in the
//!   output buffer; else the length of the text that names the first
//!   difference there. A fault in Node traps.
//! - `full_replay_at() -> ptr`: four `u64`s at one address for the
//!   instance, written before each step of a replay: the life, with its
//!   kernel thread's number above bit 32, the input, the event and its
//!   kind. After a trap a runner reads them with no call.
//! - `full_rot(config, server)`: in the world of `config`, the server whose
//!   disk has one batch go bad in each seed to come, `0xffffffff` for none
//!   (`sim::full_journal::Rot`).

use crate::full::{setting, with_io, with_world};
use crate::whole;
use sim::full::FullConfig;
use sim::replay::{replay_server, At, Opts};
use std::cell::RefCell;

thread_local! {
    /// Where a replay is. Boxed, so its address stays the instance's. The
    /// views' replays (`views.rs`) write here too.
    pub(crate) static AT: RefCell<Box<At>> = RefCell::new(Box::new([0; 4]));
}

/// What a replay makes each Node with: configuration `config`'s cluster,
/// `flow` dials and Raft path (an index in `FullConfig::ALL`), its ring cap
/// `ring_cap` unless that is 0, the run's seed, the server and the tapes'
/// spacing, the setting's number, and the rule switched off.
pub(crate) fn opts(
    config: u32,
    seed: u64,
    (server, every, ring_cap, threads): (u32, u32, u32, u32),
    plant: Option<&'static str>,
) -> Opts {
    let cfg =
        FullConfig::ALL.get(ix(config)).unwrap_or_else(|| panic!("full_replay: no configuration of index {config}"));
    let setting = setting(threads);
    let mut dials = cfg.dials(setting);
    if ring_cap != 0 {
        dials.ring_cap = u64::from(ring_cap);
    }
    Opts { names: cfg.names(), seed, server, every, dials, plant, setting, ping_ms: cfg.ping_ms }
}

fn ix(n: u32) -> usize {
    usize::try_from(n).expect("a u32 fits a usize")
}

/// A trace's lives, each its tapes and its ids as text, then its journal.
pub(crate) type Split<'a> = (Vec<Vec<&'a [u8]>>, Vec<&'a str>, &'a [u8]);

/// `full_trace`'s layout: `lives` lives, each a `u32` count of tapes, each
/// tape's `u32` length and its bytes, then the `u32` length and the bytes
/// of the life's ids as text (`full_ids`); then the journal.
pub(crate) fn split(bytes: &[u8], lives: u32) -> Split<'_> {
    let mut at = 0usize;
    let number = |at: &mut usize| {
        let n = bytes.get(*at..*at + 4).expect("full: a trace's number");
        *at += 4;
        ix(u32::from_le_bytes(n.try_into().expect("four bytes")))
    };
    let (mut tapes, mut ids) = (Vec::new(), Vec::new());
    for _ in 0..lives {
        let mut threads = Vec::new();
        for _ in 0..number(&mut at) {
            let n = number(&mut at);
            threads.push(bytes.get(at..at + n).expect("full: a tape's bytes"));
            at += n;
        }
        tapes.push(threads);
        let n = number(&mut at);
        let text = bytes.get(at..at + n).expect("full: a life's ids");
        ids.push(core::str::from_utf8(text).expect("full: a life's ids are text"));
        at += n;
    }
    (tapes, ids, &bytes[at..])
}

// Why each export below is sound: `no_mangle` gives the function a fixed
// symbol name, which is `unsafe` only because two symbols of one name would
// clash. The names here start with `full_replay` or `full_rot`, and no other
// symbol of the module does. Each function takes and returns plain numbers
// only; a pointer it returns is an address JavaScript reads through its view
// of the module's memory, never one this side reads through.

/// Replays one server's tapes; see the module's text.
// SAFETY: the name `full_replay` is unique in the module; see the note above.
#[allow(unsafe_code, clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub extern "C" fn full_replay(
    config: u32,
    seed_lo: u32,
    seed_hi: u32,
    server: u32,
    every: u32,
    ring_cap: u32,
    threads: u32,
    first: u32,
    lives: u32,
    len: u32,
) -> u32 {
    with_io(len, |bytes, output, plant| {
        let (tapes, ids, journal) = split(bytes, lives);
        let o = opts(config, whole(seed_lo, seed_hi), (server, every, ring_cap, threads), plant);
        let r = AT.with_borrow_mut(|at| replay_server(&o, first, (&tapes, &ids), journal, at));
        output.clear();
        match r {
            Ok(n) => {
                output.extend_from_slice(&n.to_le_bytes());
                0
            }
            Err(text) => {
                output.extend_from_slice(text.as_bytes());
                u32::try_from(output.len()).expect("a length fits 32 bits")
            }
        }
    })
}

/// Where a replay is: the address of its four words.
// SAFETY: the name `full_replay_at` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn full_replay_at() -> *const u64 {
    AT.with_borrow(|at| at.as_ptr())
}

/// The fault seed's dial, in the world of `config`.
// SAFETY: the name `full_rot` is unique in the module; see the note above.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn full_rot(config: u32, server: u32) {
    with_world(config, |w| w.set_rot((server != u32::MAX).then_some(server)));
}
