//! R9's export (spec/RECORDER.md 2.8, as built at R9): the line view of one
//! replayed life, for the replay of each method call it ran. Beside
//! `replay.rs`'s, on `full.rs`'s buffers.
//!
//! - `full_replay_lines(config, seed_lo, seed_hi, server, every, ring_cap,
//!   threads, life, len) -> len` replays the input buffer's first `len`
//!   bytes, in `full_trace`'s layout with one life, life `life`'s threads'
//!   tapes, then the server's journal, with each Node made as `full_replay`
//!   makes it. 0 when the life replays the same, its line view in the output
//!   buffer (`sim::replay::replay_lines` of a server of one thread,
//!   `sim::replay_hub::replay_line` of one of several: for each line call a `u8` kind, a `u32`
//!   input number, a `u64` result, and a take's or a read's bytes); else the
//!   length of the text that names the first difference there. A fault in
//!   Node traps; `full_replay_at`'s words then say where.

use crate::full::with_io;
use crate::replay::{opts, split, AT};
use crate::whole;
use sim::full::Setting;
use sim::replay::replay_lines;
use sim::replay_hub::replay_line;

// Why the export below is sound: `no_mangle` gives the function a fixed
// symbol name, which is `unsafe` only because two symbols of one name would
// clash. Its name starts with `full_replay_lines`, and no other symbol of
// the module does. It takes and returns plain numbers only.

/// The line view of one replayed life; see the module's text.
// SAFETY: the name `full_replay_lines` is unique in the module; see the note above.
#[allow(unsafe_code, clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub extern "C" fn full_replay_lines(
    config: u32,
    seed_lo: u32,
    seed_hi: u32,
    server: u32,
    every: u32,
    ring_cap: u32,
    threads: u32,
    life: u32,
    len: u32,
) -> u32 {
    with_io(len, |bytes, output, plant| {
        let (tapes, journal) = split(bytes, 1);
        let tapes = tapes.first().map_or(&[][..], Vec::as_slice);
        let o = opts(config, whole(seed_lo, seed_hi), (server, every, ring_cap, threads), plant);
        let r = AT.with_borrow_mut(|at| {
            if o.setting == Setting::One {
                let tape = tapes.first().copied().unwrap_or_default();
                replay_lines(&o, (life, 0), tape, journal, at, output)
            } else {
                replay_line(&o, life, tapes, journal, at, output)
            }
        });
        match r {
            Ok(_) => 0,
            Err(text) => {
                output.clear();
                output.extend_from_slice(text.as_bytes());
                u32::try_from(output.len()).expect("a length fits 32 bits")
            }
        }
    })
}
