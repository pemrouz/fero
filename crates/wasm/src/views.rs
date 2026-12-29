//! The views' exports: what one replayed life gave its main thread (its line
//! view, spec/RECORDER.md 2.8) and what each of its threads sent (its sent
//! view, 2.10), for the replay of a method call and for the viewer. On
//! `full.rs`'s buffers.
//!
//! - `full_replay_views(config, seed_lo, seed_hi, server, every, ring_cap,
//!   threads, life, len) -> len` (spec/SHELL.md 2.15) replays the input buffer's
//!   first `len` bytes, in `full_trace`'s layout with one life, life `life`'s
//!   threads' tapes, then the server's journal, each thread once, with Node
//!   made as `full_replay` makes it. 0 when every thread replays the same,
//!   with the life's views in the output buffer: each thread's sent view, a
//!   `u32` length and its bytes, in thread order, then its line view
//!   (`sim::replay_hub::replay_views`); else the length of the text that
//!   names the first difference there. A fault in Node traps;
//!   `full_replay_at`'s words then say where.
//! - `full_replay_sent(config, seed_lo, seed_hi, server, every, ring_cap,
//!   threads, life, thread, len) -> len` replays the input buffer's first
//!   `len` bytes, in `full_trace`'s layout with one life of one tape, the
//!   one of life `life`'s kernel thread `thread`, then the server's journal,
//!   with Node made as `full_replay` makes it: for a life of which another
//!   thread does not replay the same. 0 when this one does, its sent view in
//!   the output buffer (`sim::replay::replay_sent`: for each input, each
//!   frame Node handed out with its link, then each batch it proposed with
//!   its group); else, and at a fault, as `full_replay_views`.

use crate::full::with_io;
use crate::replay::{opts, split, AT};
use crate::whole;
use sim::replay::replay_sent;
use sim::replay_hub::replay_views;

// Why each export below is sound: `no_mangle` gives the function a fixed
// symbol name, which is `unsafe` only because two symbols of one name would
// clash. The names are `full_replay_views` and `full_replay_sent`, and no
// other symbol of the module has either. Each takes and returns plain
// numbers only.

/// The views of one replayed life; see the module's text.
// SAFETY: the name `full_replay_views` is unique in the module; see the note above.
#[allow(unsafe_code, clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub extern "C" fn full_replay_views(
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
        let (tapes, ids, journal) = split(bytes, 1);
        let tapes = tapes.first().map_or(&[][..], Vec::as_slice);
        let ids = ids.first().copied().unwrap_or("-");
        let o = opts(config, whole(seed_lo, seed_hi), (server, every, ring_cap, threads), plant);
        let (mut sent, mut line) = (Vec::new(), Vec::new());
        let r = AT.with_borrow_mut(|at| replay_views(&o, life, (tapes, ids), journal, at, Some(&mut sent), &mut line));
        output.clear();
        match r {
            Ok(_) => {
                for v in &sent {
                    output.extend_from_slice(&length(v).to_le_bytes());
                    output.extend_from_slice(v);
                }
                output.extend_from_slice(&line);
                0
            }
            Err(text) => {
                output.extend_from_slice(text.as_bytes());
                length(output)
            }
        }
    })
}

fn length(bytes: &[u8]) -> u32 {
    u32::try_from(bytes.len()).expect("a length fits 32 bits")
}

/// The sent view of one replayed life; see the module's text.
// SAFETY: the name `full_replay_sent` is unique in the module; see the note above.
#[allow(unsafe_code, clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub extern "C" fn full_replay_sent(
    config: u32,
    seed_lo: u32,
    seed_hi: u32,
    server: u32,
    every: u32,
    ring_cap: u32,
    threads: u32,
    life: u32,
    thread: u32,
    len: u32,
) -> u32 {
    with_io(len, |bytes, output, plant| {
        let (tapes, ids, journal) = split(bytes, 1);
        let tape = tapes.iter().flatten().next().copied().unwrap_or_default();
        let ids = ids.first().copied().unwrap_or("-");
        let o = opts(config, whole(seed_lo, seed_hi), (server, every, ring_cap, threads), plant);
        let r = AT.with_borrow_mut(|at| replay_sent(&o, (life, thread), (tape, ids), journal, at, output));
        match r {
            Ok(_) => 0,
            Err(text) => {
                output.clear();
                output.extend_from_slice(text.as_bytes());
                length(output)
            }
        }
    })
}
