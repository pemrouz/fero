//! The recorder's tape (SHAPES 10.4, 11.10; `spec/RECORDER.md` 2.2 and 3):
//! every input the kernel steps on, whole and in order, for each
//! kernel thread of a life.
//!
//! **The file.** A tape file is SHAPES 6.2's header, file kind 3, then, in
//! a life's later files, what stood as the file began ([`Stood`]), then
//! events. Under a test world the header's lease epoch is the life and its
//! member id the world's id for the server (RECORDER TE6).
//!
//! **An event.** A kind `u8` (SHAPES 11.10), a length `varint`, then the
//! body, by kind. The reader takes nothing past the body's length and wants
//! every byte of it read: a body with bytes after its fields is refused.
//!
//! **Kind 18** is retired: this module neither writes nor reads it, and a
//! tape that holds one is refused as a kind it does not know
//! ([`kind::RETIRED`]).
//!
//! `event` holds an event and its writer, `read` the strict reader and what
//! a refused tape says, `hands` the hand-offs of kind 23, `lists` the lists
//! an event holds as bytes, `part` a frame taken in part, `pointed` a
//! frame's pointer form, `gave` what a line call gave and `fnv` the digest.

mod event;
mod fnv;
mod gave;
mod hands;
mod lists;
mod part;
mod pointed;
mod read;

pub use event::{call_kind, form, kind_call, log, put_body, put_event, Ends, Event, Group, Pointer};
pub use fnv::Fnv;
pub use hands::{hand, put_hand, read_hand, Hand};
pub use lists::{
    addresses, chains, cut, put_addresses, put_chains, put_cut, put_rising, put_sessions, rising, sessions, Addresses,
    Chains, Cut, Rising, Sessions,
};
pub use part::{part_of, put_part};
pub use pointed::{leave_out, put_back};
pub use read::{called, read, Bad, Events, Read, Refusal, Stood};

use alloc::vec::Vec;

use crate::num::{len64, put_varint, varint_len};

pub use crate::file::{Header, HEADER, MAGIC};

/// SHAPES 11.4: a recorder tape is file kind 3.
pub const FILE_KIND: u8 = 3;

/// SHAPES 6.2 field 3: the tape's format version. 4 is the one whose
/// restore's pieces (kind 6) name their group. A reader refuses any other.
pub const VERSION: u16 = 4;

/// Bit 31 of a frame event's link: the event is in its pointer form
/// ([`Event::Pointed`]). A frame received never has it: only Node's local
/// links do, and they take no frames.
pub const POINTED: u32 = 1 << 31;

/// The event kinds of SHAPES 11.10, by name.
pub mod kind {
    /// A frame received on a link.
    pub const FRAME: u8 = 1;
    /// A journal pointer, standing alone.
    pub const POINTER: u8 = 2;
    /// A tick of the clocks.
    pub const TICK: u8 = 3;
    /// An fsync done.
    pub const FSYNC: u8 = 4;
    /// A store call done (slice 2 or later).
    pub const STORE: u8 = 5;
    /// A boot's replay.
    pub const BOOT: u8 = 6;
    /// A bad batch found.
    pub const BAD_BATCH: u8 = 7;
    /// Writes handed in: call 1's buffer, whole (TE1).
    pub const HAND_IN: u8 = 8;
    /// A link up, with the peer's `HELLO`.
    pub const LINK_UP: u8 = 9;
    /// A link down.
    pub const LINK_DOWN: u8 = 10;
    /// A take: call 2.
    pub const TAKE: u8 = 11;
    /// A listen: call 7.
    pub const LISTEN: u8 = 12;
    /// A read of rows: call 6 (TE8).
    pub const READ: u8 = 13;
    /// An open or close of a resource: call 8 (TE2).
    pub const OPEN: u8 = 14;
    /// A drain of the tape: call 5 (TE2).
    pub const DRAIN: u8 = 15;
    /// A read of health: call 4 (TE2; built in 1b).
    pub const HEALTH: u8 = 16;
    /// The effects digest, not an input (TE4).
    pub const DIGEST: u8 = 17;
    /// Retired, once a Raft fact: the number is not used again, and the
    /// reader refuses it as a kind it does not know ([`super::Bad::Kind`]).
    pub const RETIRED: u8 = 18;
    /// A local subscription: call 3 (TE2).
    pub const SUB: u8 = 19;
    /// Bytes a link sent (TE2).
    pub const SENT: u8 = 20;
    /// A log read below the ring (TE9).
    pub const LOG: u8 = 21;
    /// A fresh point: call 9 (server/DESIGN.md 2.13).
    pub const FRESH: u8 = 22;
    /// A hand-off between kernel threads, under `group` (spec/SHELL.md
    /// 2.15).
    pub const HAND: u8 = 23;
    /// A line call recorded whole on the front thread, under `group`
    /// (`input-recorder.6`).
    pub const CALL: u8 = 24;
    /// A frame received in part, under `group` (`input-recorder.2`).
    pub const PART: u8 = 25;
    /// Free space posted to the thread (spec/HEAL.md 2.11).
    pub const FREE: u8 = 26;
    /// A seal held: the step on the next input seals nothing at its end
    /// (spec/SHELL.md 2.2).
    pub const HELD: u8 = 27;
    /// A step's questions: call 10 (spec/STEPS.md).
    pub const STEP: u8 = 28;
    /// A step of a group's save, or a run of a save loaded (spec/HEAL.md
    /// 2.10).
    pub const SAVE: u8 = 29;
    /// What a line call gave the main thread, on the front thread's tape
    /// under `group`: no input (spec/RECORDER.md 2.1).
    pub const GAVE: u8 = 30;
    /// What stood at a file's start: the file's, and no event
    /// ([`Stood`](super::Stood)).
    pub const STOOD: u8 = 31;
    /// The highest event's kind; every kind from 1 to it is drawn but
    /// [`RETIRED`].
    pub const LAST: u8 = 30;

    /// Whether an event of kind `k` is an input: neither a digest, a seal
    /// held nor what a call gave.
    #[must_use]
    pub const fn is_input(k: u8) -> bool {
        !matches!(k, DIGEST | HELD | GAVE)
    }
}

/// Appends the header of a tape file: SHAPES 6.2, file kind 3, version 4.
pub fn put_header(out: &mut Vec<u8>, h: &Header) {
    crate::file::put_header(out, FILE_KIND, VERSION, h);
}

/// Appends what stood as a tape file began, which goes behind its header.
pub fn put_stood(out: &mut Vec<u8>, s: &Stood<'_>) {
    out.push(kind::STOOD);
    put_varint(out, u64::from(varint_len(s.trips)) + len64(s.events));
    put_varint(out, s.trips);
    out.extend_from_slice(s.events);
}

/// The most a fresh point's number can be in a life (server/DESIGN.md
/// 2.13): 2^32, as SHAPES 10.1 bounds it (call 9).
pub const MOST_TARGET: u64 = 1 << 32;
