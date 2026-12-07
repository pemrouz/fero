//! The line's calls as Node takes them (SHAPES 10.1; server/DESIGN.md 2.5
//! and 2.6).
//!
//! The line is how the main thread's JavaScript calls into the kernel. Each
//! call is one Node input, put on the tape before Node chooses where it goes
//! (`input-recorder.6`, in `node.rs`). The line checks each call's bytes
//! with the tape's reader before the step (spec/RECORDER.md 7.2 item 4), so
//! Node takes a call as given. A call that fills a buffer carries it, and
//! `NodeOut::line` says how many bytes it filled.
//!
//! As built at S3a, Node does nothing with a drain, since the caller copies
//! the tape, and every other call panics after its record, naming the step
//! that builds it (server/DESIGN.md 6).

use wire::num::{ix64, len64};
use wire::tape::Event;

use crate::node::NodeOut;

/// One call over the line: calls 1 to 3 and 5 to 8 of SHAPES 10.1. Call 4,
/// read health, is 1b's.
#[derive(Debug, PartialEq, Eq)]
pub enum LineCall<'a> {
    /// Call 1: the writes of runs and own asks, as SHAPES 10.2's bytes.
    HandIn(&'a [u8]),
    /// Call 2: a take, into the caller's buffer.
    Take(&'a mut [u8]),
    /// Call 3: a local subscription's `SUB` or `END` message on local link
    /// `link`, as SHAPES 7.2 draws it.
    Sub {
        /// The local link's number.
        link: u32,
        /// The whole message: verb, flags, length, body.
        message: &'a [u8],
    },
    /// Call 5: a drain of the tape, into a buffer of `room` bytes. The
    /// caller copies the tape itself.
    Drain {
        /// The caller's buffer's size.
        room: u64,
    },
    /// Call 6: a read of rows, in one of SHAPES 10.1's five forms, into the
    /// caller's buffer.
    Read {
        /// The resource's number.
        resource: u64,
        /// The form, 1 to 5.
        form: u8,
        /// The form's operands, as SHAPES 10.1 draws them.
        operands: &'a [u8],
        /// The caller's buffer, which the read fills.
        buf: &'a mut [u8],
    },
    /// Call 7: whether anything listens to a resource's rows, and to which
    /// fields.
    Listen {
        /// The resource's number.
        resource: u64,
        /// Whether anything listens.
        on: bool,
        /// The fields, as SHAPES 10.1 draws them.
        fields: &'a [u8],
    },
    /// Call 8: open a resource by name, with its options as a value.
    Open {
        /// The resource's name.
        name: &'a str,
        /// Its options (SHAPES 4).
        options: &'a [u8],
    },
    /// Call 8: close a resource.
    Close {
        /// The resource's number.
        resource: u64,
    },
}

impl LineCall<'_> {
    /// The call's tape event (SHAPES 10.4): its input whole, a buffer by its
    /// size.
    pub(crate) fn event(&self) -> Event<'_> {
        match self {
            LineCall::HandIn(b) => Event::HandIn(b),
            LineCall::Take(buf) => Event::Take { room: len64(buf) },
            LineCall::Sub { link, message } => Event::Sub { link: *link, message },
            LineCall::Drain { room } => Event::Drain { room: *room },
            LineCall::Read { resource, form, operands, buf } => {
                Event::Read { resource: *resource, room: len64(buf), form: *form, operands }
            }
            LineCall::Listen { resource, on, fields } => Event::Listen { resource: *resource, on: *on, fields },
            LineCall::Open { name, options } => Event::Open { name, options },
            LineCall::Close { resource } => Event::Close { resource: *resource },
        }
    }

    /// The bytes the call filled: the first `line` of its buffer, for a take
    /// or a read; none for the others.
    pub(crate) fn filled(&self, line: u64) -> &[u8] {
        match self {
            LineCall::Take(buf) | LineCall::Read { buf, .. } => &buf[..ix64(line.min(len64(buf)))],
            _ => &[],
        }
    }
}

/// Takes a call, after its record. As built at S3a a drain does nothing in
/// Node and fills nothing; every other call panics, naming its step.
pub(crate) fn take(call: &mut LineCall<'_>, out: &mut NodeOut) {
    match call {
        LineCall::Drain { .. } => out.line = 0,
        LineCall::HandIn(_) => not_built("HandIn", "S5a"),
        LineCall::Sub { .. } => not_built("Sub", "S3f"),
        LineCall::Take(_) => not_built("Take", "S3b"),
        LineCall::Read { .. } => not_built("Read", "S3b"),
        LineCall::Listen { .. } => not_built("Listen", "S3b"),
        LineCall::Open { .. } => not_built("Open", "S3b"),
        LineCall::Close { .. } => not_built("Close", "S3b"),
    }
}

/// The panic of a call whose function is not built yet, as the door's.
fn not_built(call: &str, step: &str) -> ! {
    panic!("kernel: LineCall::{call} is not built yet; step {step} builds it (server/DESIGN.md 6)")
}
