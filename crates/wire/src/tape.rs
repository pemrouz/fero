//! The recorder's tape (SHAPES 10.4, 11.10; `spec/RECORDER.md` 2.2 and 3):
//! every input the kernel steps on, whole and in order, in one file per
//! life of a process.
//!
//! **The file.** A tape file is SHAPES 6.2's header, file kind 3, then
//! events. Under a test world the header's lease epoch is the life and its
//! member id the world's id for the server (RECORDER TE6).
//!
//! **An event.** A kind `u8` (SHAPES 11.10), a length `varint`, then the
//! body, by kind. The reader takes nothing past the body's length and wants
//! every byte of it read: a body with bytes after its fields is refused.
//!
//! **A torn end.** A process can stop while it writes an event. Bytes that
//! end inside an event's kind, length or body, at the very end of the file,
//! are a torn last event: [`read`] cuts them and says how many it cut, as
//! boot cuts a torn journal row (`journal.5`; RECORDER TE7). Bytes that are
//! whole but wrong are refused, wherever they are.
//!
//! **Bulk bytes by pointer.** A batch the journal holds goes on the tape as
//! a journal pointer, a first chain number and a count of rows, never as its
//! bytes (`input-recorder.3`). In slice 1a the pointers were a Raft fact's
//! entries (kind 18, retired at H4c) and a log read's entry (kind 21), into
//! the stand-in journal the world kept. Since step H4c a member frame whose
//! batches the step wrote as rows goes on in its pointer form (SHAPES 10.4,
//! kind 1): the link with bit 31 set ([`POINTED`]), the list of rows as a
//! read-back's, then the frame with each batch left out ([`leave_out`],
//! [`put_back`]). Its reader checks the list as a read-back's and that the
//! frame's header says at least an empty batch's 55 bytes more for each
//! row named than the bytes left; the rest is the replay's, which puts
//! each batch back from the journal and reads the frame whole.
//!
//! **The digest.** [`Fnv`] is FNV-1a 64 made running: the kernel folds each
//! step's effects into it, and puts it on the tape every so many inputs as
//! kind 17, so a replay can compare (RECORDER 2.4).
//!
//! **What the reader reads** (SHAPES 10.4, "One legal form"). Each call's
//! input is read as SHAPES 10.1 draws it in bytes: a listen's fields as
//! field paths, a read's operands by its form, an open's name and options
//! as text and a value. Bytes this module carries but does not read: a
//! frame (SHAPES 7.1) past its header's length, a `HELLO` body, a `SUB` or
//! `END` message past 7.2's verb and length, and the hand-in buffer. The
//! tape records them whole; the kernel's step reads them. A frame event
//! checks only that it holds one whole frame by 7.1's length, the `u32` at
//! its bytes 4 to 8: a frame with a wrong magic or checksum is still an
//! input the kernel steps on, and ends its link. A journal pointer as an
//! event of its own (kind 2), a store call (5) and a read of health (16)
//! are read, though slice 1a writes none of them.
//!
//! **A Raft fact** (kind 18, a stand-in of slice 1a) retired at H4c's step
//! 4 (spec/SHELL.md 5.1): this module neither writes nor reads it, and a
//! tape that holds one is refused as a kind it does not know
//! ([`kind::RETIRED`]).
//!
//! **A log read** (kind 21, since R1b; RECORDER TE9): what Node feeds
//! `flow` from a group's log for a reader below the ring, an input from
//! outside the kernel. Form 1 says where the log starts: its first kept
//! index and each slot's position at the cut below it, the slots strictly
//! rising and each below 4,096, as a cursor holds them, so a cut has one
//! form. Form 2 is one entry: its index and its batch by journal pointer,
//! a count of 0 with a first chain number of 0 for an entry that holds
//! none, and never more than one batch. A sequence and
//! an index are read as any `varint`: whether they are a version's or the
//! log's is `flow`'s to judge, and a replay must take every input Node was
//! given.
//!
//! The bytes follow SHAPES as stage 0 left it for slice 1a (TE1 to TE8 and
//! 10.1's inputs in bytes).
//!
//! The reasons a tape is refused are [`Bad`], here and not in
//! [`crate::Refused`], since only a tape has them; a field's own refusal
//! comes as [`Bad::Field`].

use alloc::vec::Vec;

use crate::num::{len64, put_u16, put_u32, put_u64, put_varint, varint_len};
use crate::slot::SLOTS;
use crate::text::put_text;
use crate::value::Keys;
use crate::{Reader, Refused};

pub use crate::file::{Header, HEADER, MAGIC};

/// SHAPES 11.4: a recorder tape is file kind 3.
pub const FILE_KIND: u8 = 3;

/// SHAPES 6.2 field 3: the tape's format version.
pub const VERSION: u16 = 1;

/// A frame's header (SHAPES 7.1): magic 1, version 1, reserved 2, body
/// length 4, checksum 4.
pub const FRAME_HEAD: u32 = 12;

/// A message's head (SHAPES 7.2): verb 1, flags 1, length 4.
pub const MESSAGE_HEAD: u32 = 6;

/// Bit 31 of a frame event's link: the event is in its pointer form
/// ([`Event::Pointed`]). A frame received never has it: only Node's local
/// links do, and they take no frames.
pub const POINTED: u32 = 1 << 31;

/// An `APPEND`'s bytes before its entries' count (SHAPES 7.4): the group
/// 18, from, to and term 8 each, then the previous term, the previous
/// index and the commit, 8 each.
const APPEND_FIELDS: u64 = 66;

/// SHAPES 11.1: the verb of a `SUB`.
pub const VERB_SUB: u8 = 0x30;

/// SHAPES 11.1: the verb of an `END`.
pub const VERB_END: u8 = 0x33;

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
    /// Once a Raft fact, while Raft sat outside the kernel (TE3; 1a only),
    /// retired at H4c's step 4: the number is not used again, and the
    /// reader refuses it as a kind it does not know ([`super::Bad::Kind`]).
    pub const RETIRED: u8 = 18;
    /// A local subscription: call 3 (TE2).
    pub const SUB: u8 = 19;
    /// Bytes a link sent (TE2).
    pub const SENT: u8 = 20;
    /// A log read below the ring (TE9, since R1b).
    pub const LOG: u8 = 21;
    /// A fresh point: call 9 (server/DESIGN.md 2.13, since S5c).
    pub const FRESH: u8 = 22;
    /// A hand-off between kernel threads, under `group` (since the shell's
    /// step HT1; spec/SHELL.md 2.15 item 3).
    pub const HAND: u8 = 23;
    /// A line call recorded whole on the front thread, under `group`
    /// (since HT1; `input-recorder.6`).
    pub const CALL: u8 = 24;
    /// A frame received in part, under `group` (since HT1;
    /// `input-recorder.2`).
    pub const PART: u8 = 25;
    /// The highest kind; every kind from 1 to it is drawn but [`RETIRED`].
    pub const LAST: u8 = 25;
}

/// A hand-off's forms (SHAPES 10.4, kind 23; spec/SHELL.md 2.15 item 3).
pub mod hand {
    /// A group's leader known, to its resource's other thread.
    pub const LEADER: u8 = 1;
    /// A lapse coming, from a `#sessions` thread before its apply.
    pub const COMING: u8 = 2;
    /// A lapse held everywhere, from `io` to the `#sessions` thread.
    pub const HELD: u8 = 3;
    /// A thread's lapses, from `io` right after its open.
    pub const LAPSES: u8 = 4;
    /// A group's half of an open, from group 1's thread to group 0's.
    pub const HALF: u8 = 5;
    /// A group's half of a fresh point, from group 1's thread to group 0's.
    pub const FRESH_HALF: u8 = 6;
    /// A lapse applied, or never applied in this life.
    pub const APPLIED: u8 = 7;
    /// Kind 10 gone, from the home thread to group 1's thread.
    pub const GONE: u8 = 8;
    /// A sub dropped, from a link thread.
    pub const DROPPED: u8 = 9;
    /// A group's open or close, from the line's hub.
    pub const OPEN: u8 = 10;
    /// A fresh point asked, from the line's hub.
    pub const FRESH: u8 = 11;
    /// A gather, from the line's hub.
    pub const GATHER: u8 = 12;
}

/// One hand-off (SHAPES 10.4, kind 23): what crosses from one kernel thread
/// to another, or from `io` to a kernel thread, under `group`. A list of
/// sessions is held as its bytes, a `varint` count then each `u64`
/// ([`put_sessions`], [`sessions`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hand<'a> {
    /// Form 1: a group's leader known.
    Leader {
        /// The resource number `io` gave the open.
        resource: u64,
        /// The group.
        group: Group,
        /// Raft's term.
        term: u64,
        /// The leader: its server number plus one, 0 for none.
        leader: u64,
    },
    /// Form 2: a lapse coming.
    Coming {
        /// The `#sessions` open's resource number.
        resource: u64,
        /// The sessions.
        sessions: &'a [u8],
    },
    /// Form 3: a lapse held everywhere.
    Held {
        /// The `#sessions` open's resource number.
        resource: u64,
        /// The sessions.
        sessions: &'a [u8],
    },
    /// Form 4: a thread's lapses.
    Lapses {
        /// The life's lapsed sessions.
        lapsed: &'a [u8],
        /// The sessions whose lapse waits.
        waiting: &'a [u8],
    },
    /// Form 5: a group's half of an open.
    Half {
        /// The resource number.
        resource: u64,
        /// The group's slot run's first slot, length and group, as SHAPES
        /// 7.5 field 12 draws a run (its four zero bytes not kept).
        first: u16,
        /// The run's length.
        len: u64,
        /// The run's group.
        group: u16,
        /// The group's leader: its server number plus one, 0 for none.
        leader: u64,
        /// The group's row count.
        rows: u64,
    },
    /// Form 6: a group's half of a fresh point.
    FreshHalf {
        /// The resource number.
        resource: u64,
        /// The point's number.
        point: u64,
        /// Whether it ended first (1); 0, applied.
        ended: bool,
    },
    /// Form 7: a lapse applied, or never applied in this life.
    Applied {
        /// The `#sessions` open's resource number.
        resource: u64,
        /// The sessions.
        sessions: &'a [u8],
        /// 1, applied; 0, never applied in this life.
        applied: bool,
    },
    /// Form 8: kind 10 gone.
    Gone {
        /// The resource number.
        resource: u64,
    },
    /// Form 9: a sub dropped.
    Dropped {
        /// The link.
        link: u32,
        /// The sub number.
        sub: u64,
    },
    /// Form 10, `u8` 1: a group's open.
    Open {
        /// The resource number.
        resource: u64,
        /// The group's number, 0 or 1.
        group: u16,
        /// The resource's name.
        name: &'a str,
        /// Its options, as a value (SHAPES 4).
        options: &'a [u8],
    },
    /// Form 10, `u8` 2: a group's close.
    Close {
        /// The resource number.
        resource: u64,
    },
    /// Form 11: a fresh point asked.
    Fresh {
        /// The resource number.
        resource: u64,
        /// The point's number.
        point: u64,
    },
    /// Form 12: a gather.
    Gather,
}

impl Hand<'_> {
    /// The hand-off's form.
    #[must_use]
    pub const fn form(&self) -> u8 {
        match self {
            Hand::Leader { .. } => hand::LEADER,
            Hand::Coming { .. } => hand::COMING,
            Hand::Held { .. } => hand::HELD,
            Hand::Lapses { .. } => hand::LAPSES,
            Hand::Half { .. } => hand::HALF,
            Hand::FreshHalf { .. } => hand::FRESH_HALF,
            Hand::Applied { .. } => hand::APPLIED,
            Hand::Gone { .. } => hand::GONE,
            Hand::Dropped { .. } => hand::DROPPED,
            Hand::Open { .. } | Hand::Close { .. } => hand::OPEN,
            Hand::Fresh { .. } => hand::FRESH,
            Hand::Gather => hand::GATHER,
        }
    }

    /// The resource number the form names, if it names an open: a
    /// receiver drops a form whose number is not its group's current open
    /// (spec/SHELL.md 2.15 item 3).
    #[must_use]
    pub const fn resource(&self) -> Option<u64> {
        match self {
            Hand::Leader { resource, .. }
            | Hand::Half { resource, .. }
            | Hand::FreshHalf { resource, .. }
            | Hand::Gone { resource }
            | Hand::Open { resource, .. }
            | Hand::Close { resource }
            | Hand::Fresh { resource, .. } => Some(*resource),
            _ => None,
        }
    }

    /// How many bytes its body takes after the form.
    fn len(&self) -> u64 {
        let v = |n: u64| u64::from(varint_len(n));
        match self {
            Hand::Leader { resource, term, leader, .. } => v(*resource) + 18 + v(*term) + v(*leader),
            Hand::Coming { resource, sessions } | Hand::Held { resource, sessions } => v(*resource) + len64(sessions),
            Hand::Lapses { lapsed, waiting } => len64(lapsed) + len64(waiting),
            Hand::Half { resource, len, leader, rows, .. } => {
                v(*resource) + 2 + v(*len) + 2 + 4 + v(*leader) + v(*rows)
            }
            Hand::FreshHalf { resource, point, .. } => v(*resource) + v(*point) + 1,
            Hand::Applied { resource, sessions, .. } => v(*resource) + len64(sessions) + 1,
            Hand::Gone { resource } => v(*resource),
            Hand::Dropped { sub, .. } => 4 + v(*sub),
            Hand::Open { resource, name, options, .. } => {
                let n = len64(name.as_bytes());
                1 + v(*resource) + 2 + v(n) + n + len64(options)
            }
            Hand::Close { resource } => 1 + v(*resource),
            Hand::Fresh { resource, point } => v(*resource) + v(*point),
            Hand::Gather => 0,
        }
    }
}

/// Appends a hand-off's form and body: kind 23's body (SHAPES 10.4). It
/// writes what it is given; the reader is the check.
pub fn put_hand(out: &mut Vec<u8>, h: &Hand<'_>) {
    out.push(h.form());
    match h {
        Hand::Leader { resource, group, term, leader } => {
            put_varint(out, *resource);
            put_group(out, group);
            put_varint(out, *term);
            put_varint(out, *leader);
        }
        Hand::Coming { resource, sessions } | Hand::Held { resource, sessions } => {
            put_varint(out, *resource);
            out.extend_from_slice(sessions);
        }
        Hand::Lapses { lapsed, waiting } => {
            out.extend_from_slice(lapsed);
            out.extend_from_slice(waiting);
        }
        Hand::Half { resource, first, len, group, leader, rows } => {
            put_varint(out, *resource);
            put_u16(out, *first);
            put_varint(out, *len);
            put_u16(out, *group);
            out.extend_from_slice(&[0; 4]);
            put_varint(out, *leader);
            put_varint(out, *rows);
        }
        Hand::FreshHalf { resource, point, ended } => {
            put_varint(out, *resource);
            put_varint(out, *point);
            out.push(u8::from(*ended));
        }
        Hand::Applied { resource, sessions, applied } => {
            put_varint(out, *resource);
            out.extend_from_slice(sessions);
            out.push(u8::from(*applied));
        }
        Hand::Gone { resource } => put_varint(out, *resource),
        Hand::Dropped { link, sub } => {
            put_u32(out, *link);
            put_varint(out, *sub);
        }
        Hand::Open { resource, group, name, options } => {
            out.push(1);
            put_varint(out, *resource);
            put_u16(out, *group);
            put_text(out, name);
            out.extend_from_slice(options);
        }
        Hand::Close { resource } => {
            out.push(2);
            put_varint(out, *resource);
        }
        Hand::Fresh { resource, point } => {
            put_varint(out, *resource);
            put_varint(out, *point);
        }
        Hand::Gather => {}
    }
}

/// Reads one hand-off, its form and body, strictly, from all of `bytes`:
/// kind 23's body, as [`put_hand`] writes it.
///
/// # Errors
/// As the tape's reader refuses kind 23's body.
pub fn read_hand<'a>(bytes: &'a [u8], keys: &mut Keys) -> Result<Hand<'a>, Bad> {
    let mut b = Reader::new(bytes);
    let h = hand_body(&mut b, keys)?;
    if !b.is_done() {
        return Err(Bad::Trailing);
    }
    Ok(h)
}

/// Appends a list of sessions: a `varint` count, then each `u64`.
pub fn put_sessions(out: &mut Vec<u8>, sessions: &[u64]) {
    put_varint(out, len64(sessions));
    for &s in sessions {
        put_u64(out, s);
    }
}

/// The sessions of a list read before ([`put_sessions`]), in order. It
/// gives nothing past a byte it cannot read.
#[must_use]
pub fn sessions(bytes: &[u8]) -> Sessions<'_> {
    let mut r = Reader::new(bytes);
    let left = r.varint().unwrap_or(0);
    Sessions { r, left }
}

/// The sessions of a list ([`sessions`]).
#[derive(Clone, Copy, Debug)]
pub struct Sessions<'a> {
    r: Reader<'a>,
    left: u64,
}

impl Iterator for Sessions<'_> {
    type Item = u64;

    fn next(&mut self) -> Option<u64> {
        if self.left == 0 {
            return None;
        }
        self.left -= 1;
        self.r.u64().ok()
    }
}

/// Appends a strictly rising list of numbers: a `varint` count, then each
/// as a `varint`. A take's threads (kind 24) and a frame's places (kind
/// 25) are such lists.
pub fn put_rising(out: &mut Vec<u8>, numbers: &[u64]) {
    put_varint(out, len64(numbers));
    for &n in numbers {
        put_varint(out, n);
    }
}

/// The numbers of a rising list read before ([`put_rising`]), in order.
#[must_use]
pub fn rising(bytes: &[u8]) -> Rising<'_> {
    let mut r = Reader::new(bytes);
    let left = r.varint().unwrap_or(0);
    Rising { r, left }
}

/// The numbers of a rising list ([`rising`]).
#[derive(Clone, Copy, Debug)]
pub struct Rising<'a> {
    r: Reader<'a>,
    left: u64,
}

impl Iterator for Rising<'_> {
    type Item = u64;

    fn next(&mut self) -> Option<u64> {
        if self.left == 0 {
            return None;
        }
        self.left -= 1;
        self.r.varint().ok()
    }
}

/// The tape kind whose body a line call's input is (SHAPES 10.1's call
/// numbers to 10.4's kinds), for kind 24; none for a number past 9 or 0.
#[must_use]
pub const fn call_kind(call: u8) -> Option<u8> {
    match call {
        1 => Some(kind::HAND_IN),
        2 => Some(kind::TAKE),
        3 => Some(kind::SUB),
        4 => Some(kind::HEALTH),
        5 => Some(kind::DRAIN),
        6 => Some(kind::READ),
        7 => Some(kind::LISTEN),
        8 => Some(kind::OPEN),
        9 => Some(kind::FRESH),
        _ => None,
    }
}

/// A line call's number (SHAPES 10.1) for an event of a line kind, the
/// inverse of [`call_kind`]; none for an event of another kind.
#[must_use]
pub const fn kind_call(kind: u8) -> Option<u8> {
    match kind {
        kind::HAND_IN => Some(1),
        kind::TAKE => Some(2),
        kind::SUB => Some(3),
        kind::HEALTH => Some(4),
        kind::DRAIN => Some(5),
        kind::READ => Some(6),
        kind::LISTEN => Some(7),
        kind::OPEN => Some(8),
        kind::FRESH => Some(9),
        _ => None,
    }
}

/// Appends an event's body alone, with no kind and no length: for a line
/// call, its input as SHAPES 10.1 gives it, which kind 24 carries.
pub fn put_body(out: &mut Vec<u8>, e: &Event<'_>) {
    let at = out.len();
    put_event(out, e);
    let head = 1 + crate::num::ix64(u64::from(varint_len(e.body_len())));
    out.drain(at..at + head);
}

/// The line call a kind 24 event records, read again as the event of its
/// own kind ([`call_kind`]): the input it carried, read strictly.
///
/// # Errors
/// As the reader refuses that kind's body.
pub fn called<'a>(call: u8, input: &'a [u8]) -> Result<Event<'a>, Bad> {
    let k = call_kind(call).ok_or(Bad::Call)?;
    let mut b = Reader::new(input);
    let e = body(k, &mut b, &mut Keys::new())?;
    if !b.is_done() {
        return Err(Bad::Trailing);
    }
    Ok(e)
}

/// A group (SHAPES 2): the resource id, then the group number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Group {
    /// The resource id, 16 bytes.
    pub resource: [u8; 16],
    /// The group's number in its resource, as a `u16`.
    pub group: u16,
}

/// A journal pointer (SHAPES 10.4): rows of the journal by chain number.
/// The count is at least 1: a pointer names rows. Inside a log read's
/// entry only, a count of 0 says the entry holds no batch, and then its
/// first chain number is 0 too, so the entry has one form.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pointer {
    /// The first row's chain number.
    pub first: u64,
    /// How many rows, from it on.
    pub count: u64,
}

impl From<(u64, u64)> for Pointer {
    /// The pointer to `count` rows from chain number `first`. So a caller
    /// can make one without naming the type: the kernel's walls keep the
    /// word for an address.
    fn from((first, count): (u64, u64)) -> Self {
        Pointer { first, count }
    }
}

/// A log read's form (SHAPES 10.4, kind 21).
pub mod log {
    /// Where the log starts: `LogFrom`.
    pub const FROM: u8 = 1;
    /// One entry: `Past`.
    pub const PAST: u8 = 2;
    /// Raft's read-back (since step H4b): a group's entries by their rows.
    pub const BACK: u8 = 4;
}

/// One event of a tape: an input the kernel stepped on, or the digest.
/// Each byte run is a slice of the bytes read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event<'a> {
    /// Kind 1: a frame received on `link`, whole.
    Frame {
        /// The link's number.
        link: u32,
        /// The frame: its 12-byte header, then exactly the body its length says.
        frame: &'a [u8],
    },
    /// Kind 1 in its pointer form (since step H4c; SHAPES 10.4, kind 1):
    /// a member frame whose batches the step wrote as journal rows, each
    /// left out and named by its row. On the tape the link has bit 31 set
    /// ([`POINTED`]); here it is the link's number, bit 31 clear.
    Pointed {
        /// The link's number, bit 31 clear.
        link: u32,
        /// How many batches were left out, at least 1.
        count: u64,
        /// Each left-out batch's row by its chain number, a strictly rising
        /// list in the frame's order, as [`Event::Back`]'s ([`chains`]).
        rows: &'a [u8],
        /// The frame's bytes with each named batch left out
        /// ([`leave_out`]); [`put_back`] makes it whole again.
        frame: &'a [u8],
    },
    /// Kind 2: a journal pointer standing alone.
    Pointer(Pointer),
    /// Kind 3: a tick. In 1a both clocks are world time.
    Tick {
        /// The steady clock, in nanoseconds.
        steady_ns: u64,
        /// The wall clock, in milliseconds since 1970.
        wall_ms: u64,
    },
    /// Kind 4: an fsync done (since step H4b, slice 1b's body).
    Fsync {
        /// The durable mark: the chain number of the last row the flush
        /// covers.
        durable: u64,
    },
    /// Kind 5: a store call done.
    Store {
        /// The call's number.
        call: u64,
        /// Its result code.
        code: u8,
    },
    /// Kind 6: one piece of the rows a boot read (since step H4b, slice
    /// 1b's body). The rows are in the journal.
    Boot {
        /// The piece's first chain number.
        first: u64,
        /// Its last; never below `first`.
        last: u64,
        /// Whether it is the boot's last piece.
        end: bool,
    },
    /// Kind 7: a bad batch found.
    BadBatch {
        /// Its group.
        group: Group,
        /// Its offset.
        offset: u64,
    },
    /// Kind 8: call 1's buffer as handed in, whole (TE1).
    HandIn(&'a [u8]),
    /// Kind 9: a link up, with the peer's `HELLO` body.
    LinkUp {
        /// The link's number.
        link: u32,
        /// The `HELLO` body.
        hello: &'a [u8],
    },
    /// Kind 10: a link down.
    LinkDown {
        /// The link's number.
        link: u32,
    },
    /// Kind 11: a take, with the size of the caller's buffer.
    Take {
        /// The buffer's size in bytes.
        room: u64,
    },
    /// Kind 12: a listen (call 7).
    Listen {
        /// The resource's number.
        resource: u64,
        /// Whether anything listens to its rows now.
        on: bool,
        /// The fields its listeners read: a `varint` count, then each as
        /// SHAPES 5.1's field-path list. A count of 0 is the whole row, and
        /// it is always 0 when nothing listens.
        fields: &'a [u8],
    },
    /// Kind 13: a read of rows (call 6, TE8).
    Read {
        /// The resource's number.
        resource: u64,
        /// The size of the caller's buffer: a pass's result depends on it.
        room: u64,
        /// The read's form, 1 to 5 ([`form`]).
        form: u8,
        /// The form's operands, as SHAPES 10.1 draws them.
        operands: &'a [u8],
    },
    /// Kind 14, open: call 8 opening a resource.
    Open {
        /// The resource's name.
        name: &'a str,
        /// Its options, as a value (SHAPES 4).
        options: &'a [u8],
    },
    /// Kind 14, close: call 8 closing a resource.
    Close {
        /// The resource's number.
        resource: u64,
    },
    /// Kind 15: a drain of the tape, with the size of the caller's buffer.
    Drain {
        /// The buffer's size in bytes.
        room: u64,
    },
    /// Kind 16: a read of health, with the size of the caller's buffer.
    Health {
        /// The buffer's size in bytes.
        room: u64,
    },
    /// Kind 17: the effects digest, not an input (TE4).
    Digest {
        /// How many inputs so far in this life.
        inputs: u64,
        /// The running digest so far.
        digest: u64,
    },
    /// Kind 19: a local subscription: call 3's `SUB` or `END` message.
    Sub {
        /// The local link's number.
        link: u32,
        /// The `SUB` or `END` message, as SHAPES 7.2 draws it: verb, flags,
        /// length, body.
        message: &'a [u8],
    },
    /// Kind 20: bytes a link sent.
    Sent {
        /// The link's number.
        link: u32,
        /// How many bytes the network took.
        count: u64,
    },
    /// Kind 21, form 1: where a group's log starts, for a reader below the
    /// ring (`LogFrom`).
    LogFrom {
        /// The reader's local link.
        link: u32,
        /// The reader's sub number.
        sub: u64,
        /// The log's first kept index.
        first: u64,
        /// The cut's positions: a `varint` count, then each its slot `u16`
        /// and sequence `varint`, the slots strictly rising, each below
        /// 4,096 ([`cut`]); a count of 0 when the log was never cut.
        cut: &'a [u8],
    },
    /// Kind 21, form 2: one committed entry of a group's log, for a reader
    /// below the ring (`Past`).
    Past {
        /// The reader's local link.
        link: u32,
        /// The reader's sub number.
        sub: u64,
        /// The entry's index.
        index: u64,
        /// Its batch in the stand-in journal: a count of 1, or of 0 with a
        /// first chain number of 0 for an entry that holds none.
        entry: Pointer,
    },
    /// Kind 21, form 4: Raft's read-back of a group's entries below the
    /// memory floor (since step H4b; spec/SHELL.md 2.6). Its link and sub
    /// number are 0 on the tape and not kept here.
    Back {
        /// The group.
        group: Group,
        /// The first entry's index.
        first: u64,
        /// How many entries, at least 1.
        count: u64,
        /// Each entry's row by its chain number, a strictly rising list:
        /// the first a `u64`, then each next as a `varint` step up from the
        /// one before ([`chains`]).
        rows: &'a [u8],
    },
    /// Kind 22: a fresh point (call 9), by the resource's number.
    Fresh {
        /// The resource's number.
        resource: u64,
    },
    /// Kind 23: a hand-off, under `group` (since the shell's step HT1).
    Hand(Hand<'a>),
    /// Kind 24: a line call recorded whole on the front thread, under
    /// `group` (since HT1; `input-recorder.6`).
    Called {
        /// The call's number, 1 to 9 (SHAPES 10.1).
        call: u8,
        /// Its input as SHAPES 10.1 gives it: the body of its own kind's
        /// event ([`call_kind`], [`called`]); for a take, its buffer's size.
        input: &'a [u8],
        /// For a take, the threads it gathered from, a strictly rising
        /// list ([`put_rising`]); empty for every other call.
        threads: &'a [u8],
    },
    /// Kind 25: a frame of which the thread takes some messages, not all,
    /// under `group` (since HT1; `input-recorder.2`).
    Part {
        /// The link's number.
        link: u32,
        /// The places of the messages the thread takes, from 0, a strictly
        /// rising list ([`put_rising`]), at least one and not every one.
        list: &'a [u8],
        /// The frame, whole.
        frame: &'a [u8],
    },
    /// Kind 25 in its pointer form: as kind 1's ([`Event::Pointed`]), the
    /// batches named being those of the messages on the list.
    PartPointed {
        /// The link's number, bit 31 clear.
        link: u32,
        /// The places of the messages the thread takes ([`Event::Part`]).
        list: &'a [u8],
        /// How many batches were left out, at least 1.
        count: u64,
        /// Each left-out batch's row, as [`Event::Pointed`]'s.
        rows: &'a [u8],
        /// The frame with each named batch left out.
        frame: &'a [u8],
    },
}

/// Why tape bytes were refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bad {
    /// A field's own refusal: bytes that end inside a field, or a `varint`
    /// not in its one legal form.
    Field(Refused),
    /// A header whose first four bytes are not [`MAGIC`].
    Magic,
    /// A header whose file kind is not [`FILE_KIND`].
    FileKind,
    /// A header whose format version this reader cannot read.
    Version,
    /// A header whose reserved byte is not zero.
    Reserved,
    /// A header whose checksum is not the CRC of its fields 1 to 6.
    HeaderCrc,
    /// An event kind this reader does not know: 0, past [`kind::LAST`], or
    /// [`kind::RETIRED`], which SHAPES 11.10 keeps only so no later kind
    /// takes it.
    Kind,
    /// An event's body with bytes after its fields.
    Trailing,
    /// A frame event that is not one whole frame: shorter than a frame's
    /// header, or not as long as the header's length says.
    NotOneFrame,
    /// A journal pointer with a count of 0 outside a log read's entry, or
    /// one of count 0 with a first chain number other than 0.
    EmptyPointer,
    /// A number past what its field holds: a marks reader's name part of
    /// 2^51 or more (SHAPES 10.1 call 6, form 5), or a journal pointer that
    /// runs past the last chain number.
    TooBig,
    /// A byte that must be 0 or 1 and is not: a listen's flag, or a pass's
    /// "one partition".
    Flag,
    /// A listen with fields while nothing listens, or a field path with no
    /// step: "the whole row" has one form, a count of 0.
    Fields,
    /// A read's form other than 1 to 5.
    Form,
    /// An open or close's code other than 1 (open) or 2 (close).
    OpenCode,
    /// A local subscription that is not one `SUB` or `END` message: another
    /// verb, or not as long as its length says.
    NotOneMessage,
    /// A log read (kind 21) of a form other than 1, 2 or 4; a cut whose
    /// slots do not rise strictly or name one past 4,095; an entry with
    /// more than one batch; or a read-back with a link or sub number other
    /// than 0, no entry, or chain numbers that do not rise strictly.
    LogRead,
    /// A boot piece whose first chain number is past its last (since step
    /// H4b).
    Boot,
    /// A hand-off (kind 23) of a form past 12 or of 0, a form 10 whose
    /// first byte is not 1 or 2, a group number past 1, or a list of
    /// sessions that does not read (since HT1).
    HandOff,
    /// A line call recorded (kind 24) whose number is not 1 to 9, or a
    /// take's threads that do not rise strictly (since HT1).
    Call,
    /// A frame received in part (kind 25) whose list is empty, does not
    /// rise strictly, names a place past the frame's messages, or names
    /// every one of them (since HT1).
    Part,
}

/// A read's form (SHAPES 10.1 call 6).
pub mod form {
    /// By key: a `varint` count of row keys, each a row-key list.
    pub const BY_KEY: u8 = 1;
    /// By row number: a `varint` count of row numbers, each a `varint`.
    pub const BY_NUMBER: u8 = 2;
    /// A pass: its cursor `varint`, then `u8` 0, the whole resource, or 1
    /// and a partition's row-key list.
    pub const PASS: u8 = 3;
    /// A count: no operands.
    pub const COUNT: u8 = 4;
    /// Marks: a reader's name part `u64`.
    pub const MARKS: u8 = 5;
}

impl From<Refused> for Bad {
    fn from(r: Refused) -> Self {
        Bad::Field(r)
    }
}

impl From<crate::file::Bad> for Bad {
    fn from(b: crate::file::Bad) -> Self {
        use crate::file::Bad as F;
        match b {
            F::Field(r) => Bad::Field(r),
            F::Magic => Bad::Magic,
            F::FileKind => Bad::FileKind,
            F::Version => Bad::Version,
            F::Reserved => Bad::Reserved,
            F::HeaderCrc => Bad::HeaderCrc,
        }
    }
}

/// Appends the header of a tape file: SHAPES 6.2, file kind 3, version 1.
pub fn put_header(out: &mut Vec<u8>, h: &Header) {
    crate::file::put_header(out, FILE_KIND, VERSION, h);
}

fn put_group(out: &mut Vec<u8>, g: &Group) {
    out.extend_from_slice(&g.resource);
    put_u16(out, g.group);
}

fn put_pointer(out: &mut Vec<u8>, p: &Pointer) {
    put_u64(out, p.first);
    put_varint(out, p.count);
}

/// The most a fresh point's number can be in a life (server/DESIGN.md
/// 2.13): 2^32, the bound of a Raft fact's target, which carried it, while
/// kind 18 lived (SHAPES 10.4), kept since its retirement at H4c.
pub const MOST_TARGET: u64 = 1 << 32;

/// Appends a cut's positions, for a `LogFrom`'s `cut`: their count, then
/// each `(slot, sequence)`.
pub fn put_cut(out: &mut Vec<u8>, positions: &[(u16, u64)]) {
    put_varint(out, len64(positions));
    for &(slot, seq) in positions {
        put_u16(out, slot);
        put_varint(out, seq);
    }
}

/// The `(slot, sequence)` of each position in a cut read by
/// [`Reader::tape_event`], in order. It walks bytes read strictly before,
/// and gives nothing past a byte it cannot read.
#[must_use]
pub fn cut(bytes: &[u8]) -> Cut<'_> {
    let mut r = Reader::new(bytes);
    let left = r.varint().unwrap_or(0);
    Cut { r, left }
}

/// The positions of a cut ([`cut`]).
#[derive(Clone, Copy, Debug)]
pub struct Cut<'a> {
    r: Reader<'a>,
    left: u64,
}

impl Iterator for Cut<'_> {
    type Item = (u16, u64);

    fn next(&mut self) -> Option<(u16, u64)> {
        if self.left == 0 {
            return None;
        }
        self.left -= 1;
        Some((self.r.u16().ok()?, self.r.varint().ok()?))
    }
}

/// Writes a read-back's rows ([`Event::Back`]): the first chain number as
/// a `u64`, then each next as a `varint` step up from the one before. It
/// writes what it is given; the reader is the check.
pub fn put_chains(out: &mut Vec<u8>, chains: &[u64]) {
    let mut last = None;
    for &c in chains {
        match last {
            None => put_u64(out, c),
            Some(l) => put_varint(out, c.wrapping_sub(l)),
        }
        last = Some(c);
    }
}

/// The chain numbers of a read-back's rows, read before ([`Event::Back`]),
/// in order. It walks by the structure the read checked, and gives nothing
/// past a byte it cannot read.
#[must_use]
pub fn chains(rows: &[u8]) -> Chains<'_> {
    Chains { r: Reader::new(rows), last: None }
}

/// The chain numbers of a read-back ([`chains`]).
#[derive(Clone, Copy, Debug)]
pub struct Chains<'a> {
    r: Reader<'a>,
    last: Option<u64>,
}

impl Iterator for Chains<'_> {
    type Item = u64;

    fn next(&mut self) -> Option<u64> {
        if self.r.is_done() {
            return None;
        }
        let c = match self.last {
            None => self.r.u64().ok()?,
            Some(l) => l.checked_add(self.r.varint().ok()?)?,
        };
        self.last = Some(c);
        Some(c)
    }
}

impl Event<'_> {
    /// The event's kind (SHAPES 11.10).
    #[must_use]
    pub const fn kind(&self) -> u8 {
        match self {
            Event::Frame { .. } | Event::Pointed { .. } => kind::FRAME,
            Event::Pointer(_) => kind::POINTER,
            Event::Tick { .. } => kind::TICK,
            Event::Fsync { .. } => kind::FSYNC,
            Event::Store { .. } => kind::STORE,
            Event::Boot { .. } => kind::BOOT,
            Event::BadBatch { .. } => kind::BAD_BATCH,
            Event::HandIn(_) => kind::HAND_IN,
            Event::LinkUp { .. } => kind::LINK_UP,
            Event::LinkDown { .. } => kind::LINK_DOWN,
            Event::Take { .. } => kind::TAKE,
            Event::Listen { .. } => kind::LISTEN,
            Event::Read { .. } => kind::READ,
            Event::Open { .. } | Event::Close { .. } => kind::OPEN,
            Event::Drain { .. } => kind::DRAIN,
            Event::Health { .. } => kind::HEALTH,
            Event::Digest { .. } => kind::DIGEST,
            Event::Sub { .. } => kind::SUB,
            Event::Sent { .. } => kind::SENT,
            Event::LogFrom { .. } | Event::Past { .. } | Event::Back { .. } => kind::LOG,
            Event::Fresh { .. } => kind::FRESH,
            Event::Hand(_) => kind::HAND,
            Event::Called { .. } => kind::CALL,
            Event::Part { .. } | Event::PartPointed { .. } => kind::PART,
        }
    }

    /// How many bytes the body takes, so its length goes first with no
    /// copy.
    #[must_use]
    pub fn body_len(&self) -> u64 {
        const GROUP: u64 = 18;
        let v = |n: u64| u64::from(varint_len(n));
        let pointer = |p: &Pointer| 8 + v(p.count);
        match self {
            Event::Frame { frame: b, .. } | Event::LinkUp { hello: b, .. } | Event::Sub { message: b, .. } => {
                4 + len64(b)
            }
            Event::Pointed { count, rows, frame, .. } => 4 + v(*count) + len64(rows) + len64(frame),
            Event::Pointer(p) => pointer(p),
            Event::Tick { .. } | Event::Digest { .. } => 16,
            Event::Fsync { .. } => 8,
            Event::Boot { .. } => 17,
            Event::Store { call, .. } => v(*call) + 1,
            Event::BadBatch { .. } => GROUP + 8,
            Event::HandIn(b) => len64(b),
            Event::Open { name, options } => {
                let n = len64(name.as_bytes());
                1 + v(n) + n + len64(options)
            }
            Event::Close { resource } => 1 + v(*resource),
            Event::Fresh { resource } => v(*resource),
            Event::LinkDown { .. } => 4,
            Event::Take { room } | Event::Drain { room } | Event::Health { room } => v(*room),
            Event::Listen { resource, fields, .. } => v(*resource) + 1 + len64(fields),
            Event::Read { resource, room, operands, .. } => v(*resource) + v(*room) + 1 + len64(operands),
            Event::Sent { count, .. } => 4 + v(*count),
            Event::LogFrom { sub, first, cut, .. } => 4 + v(*sub) + 1 + v(*first) + len64(cut),
            Event::Past { sub, index, entry, .. } => 4 + v(*sub) + 1 + v(*index) + pointer(entry),
            Event::Back { first, count, rows, .. } => 4 + 1 + 1 + GROUP + v(*first) + v(*count) + len64(rows),
            Event::Hand(h) => 1 + h.len(),
            Event::Called { input, threads, .. } => 1 + len64(input) + len64(threads),
            Event::Part { list, frame, .. } => 4 + len64(list) + len64(frame),
            Event::PartPointed { list, count, rows, frame, .. } => {
                4 + len64(list) + v(*count) + len64(rows) + len64(frame)
            }
        }
    }
}

/// Appends one event: its kind, its length, its body. It writes what it is
/// given; the reader is the check ([`Reader::tape_event`]).
pub fn put_event(out: &mut Vec<u8>, e: &Event<'_>) {
    out.push(e.kind());
    put_varint(out, e.body_len());
    match e {
        Event::Frame { link, frame: b } | Event::LinkUp { link, hello: b } | Event::Sub { link, message: b } => {
            put_u32(out, *link);
            out.extend_from_slice(b);
        }
        Event::Pointed { link, count, rows, frame } => {
            put_u32(out, *link | POINTED);
            put_varint(out, *count);
            out.extend_from_slice(rows);
            out.extend_from_slice(frame);
        }
        Event::Pointer(p) => put_pointer(out, p),
        Event::Tick { steady_ns: a, wall_ms: b } | Event::Digest { inputs: a, digest: b } => {
            put_u64(out, *a);
            put_u64(out, *b);
        }
        Event::Fsync { durable } => put_u64(out, *durable),
        Event::Boot { first, last, end } => {
            put_u64(out, *first);
            put_u64(out, *last);
            out.push(u8::from(*end));
        }
        Event::Store { call, code } => {
            put_varint(out, *call);
            out.push(*code);
        }
        Event::BadBatch { group, offset } => {
            put_group(out, group);
            put_u64(out, *offset);
        }
        Event::HandIn(b) => out.extend_from_slice(b),
        Event::Open { name, options } => {
            out.push(1);
            put_text(out, name);
            out.extend_from_slice(options);
        }
        Event::Close { resource } => {
            out.push(2);
            put_varint(out, *resource);
        }
        Event::LinkDown { link } => put_u32(out, *link),
        Event::Take { room } | Event::Drain { room } | Event::Health { room } => put_varint(out, *room),
        Event::Listen { resource, on, fields } => {
            put_varint(out, *resource);
            out.push(u8::from(*on));
            out.extend_from_slice(fields);
        }
        Event::Read { resource, room, form, operands } => {
            put_varint(out, *resource);
            put_varint(out, *room);
            out.push(*form);
            out.extend_from_slice(operands);
        }
        Event::Sent { link, count } => {
            put_u32(out, *link);
            put_varint(out, *count);
        }
        Event::LogFrom { link, sub, first, cut } => {
            put_u32(out, *link);
            put_varint(out, *sub);
            out.push(log::FROM);
            put_varint(out, *first);
            out.extend_from_slice(cut);
        }
        Event::Past { link, sub, index, entry } => {
            put_u32(out, *link);
            put_varint(out, *sub);
            out.push(log::PAST);
            put_varint(out, *index);
            put_pointer(out, entry);
        }
        Event::Back { group, first, count, rows } => {
            put_u32(out, 0);
            put_varint(out, 0);
            out.push(log::BACK);
            put_group(out, group);
            put_varint(out, *first);
            put_varint(out, *count);
            out.extend_from_slice(rows);
        }
        Event::Fresh { resource } => put_varint(out, *resource),
        Event::Hand(h) => put_hand(out, h),
        Event::Called { call, input, threads } => {
            out.push(*call);
            out.extend_from_slice(input);
            out.extend_from_slice(threads);
        }
        Event::Part { link, list, frame } => {
            put_u32(out, *link);
            out.extend_from_slice(list);
            out.extend_from_slice(frame);
        }
        Event::PartPointed { link, list, count, rows, frame } => {
            put_u32(out, *link | POINTED);
            out.extend_from_slice(list);
            put_varint(out, *count);
            out.extend_from_slice(rows);
            out.extend_from_slice(frame);
        }
    }
}

impl<'a> Reader<'a> {
    /// A tape's header, checked whole: magic, file kind, version, the
    /// reserved byte and the checksum.
    ///
    /// # Errors
    /// The [`Bad`] that names the first field that is wrong.
    pub fn tape_header(&mut self) -> Result<Header, Bad> {
        self.file_header(FILE_KIND, VERSION).map_err(Bad::from)
    }

    /// One event, read strictly: its kind, its length, then its body with
    /// nothing after its fields.
    ///
    /// # Errors
    /// The [`Bad`] that names what was wrong; [`Bad::Field`] of
    /// [`Refused::PastEnd`] when the bytes end inside the event.
    pub fn tape_event(&mut self) -> Result<Event<'a>, Bad> {
        self.tape_event_in(&mut Keys::new())
    }

    /// As [`Reader::tape_event`], with a room for an open's options to keep
    /// a wide object's keys in ([`Keys`]), so a reader of many events makes
    /// no heap call for them once the room is warm.
    ///
    /// # Errors
    /// As [`Reader::tape_event`].
    pub fn tape_event_in(&mut self, keys: &mut Keys) -> Result<Event<'a>, Bad> {
        let mut r = *self;
        let k = r.u8()?;
        if k == 0 || k > kind::LAST || k == kind::RETIRED {
            return Err(Bad::Kind);
        }
        let len = r.varint()?;
        let mut b = Reader::new(r.take(len)?);
        let e = body(k, &mut b, keys)?;
        if !b.is_done() {
            return Err(Bad::Trailing);
        }
        *self = r;
        Ok(e)
    }

    /// Sixteen bytes, such as a member id or a resource id.
    fn id16(&mut self) -> Result<[u8; 16], Refused> {
        let mut out = [0u8; 16];
        out.copy_from_slice(self.take(16)?);
        Ok(out)
    }

    fn group(&mut self) -> Result<Group, Refused> {
        Ok(Group { resource: self.id16()?, group: self.u16()? })
    }

    /// A journal pointer; `empty` lets a count of 0 through, with a first
    /// chain number of 0.
    fn pointer(&mut self, empty: bool) -> Result<Pointer, Bad> {
        let first = self.u64()?;
        let count = self.varint()?;
        if count == 0 && !(empty && first == 0) {
            return Err(Bad::EmptyPointer);
        }
        if count > 0 && first.checked_add(count - 1).is_none() {
            return Err(Bad::TooBig);
        }
        Ok(Pointer { first, count })
    }

    /// A cut's positions: a count, then each its slot and sequence, the
    /// slots strictly rising and each below 4,096.
    fn cut(&mut self) -> Result<&'a [u8], Bad> {
        let start = *self;
        let count = self.varint()?;
        // The least slot the next position may name; none past 4,095.
        let mut least = Some(0u16);
        for _ in 0..count {
            let slot = self.u16()?;
            self.varint()?;
            match least {
                Some(l) if slot >= l && slot < SLOTS => least = slot.checked_add(1),
                _ => return Err(Bad::LogRead),
            }
        }
        Ok(self.since(start))
    }

    /// A read-back's rows: `count` chain numbers, the first a `u64`, then
    /// each next as a `varint` step up of at least 1, none past `u64::MAX`.
    fn chains(&mut self, count: u64) -> Result<&'a [u8], Bad> {
        let start = *self;
        let mut at = self.u64()?;
        for _ in 1..count {
            let step = self.varint()?;
            if step == 0 {
                return Err(Bad::LogRead);
            }
            at = at.checked_add(step).ok_or(Bad::TooBig)?;
        }
        Ok(self.since(start))
    }

    /// A byte that is 0 or 1.
    fn flag(&mut self) -> Result<bool, Bad> {
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(Bad::Flag),
        }
    }

    /// A row-key list (SHAPES 5.1): a count of steps, at least 1, then the
    /// steps.
    fn row_key(&mut self) -> Result<(), Refused> {
        let mut r = *self;
        if r.varint()? == 0 {
            return Err(Refused::EmptyKey);
        }
        self.steps()?;
        Ok(())
    }

    /// A listen's fields: a count, then each a field path of one step at
    /// least; a count of 0 when nothing listens.
    fn fields(&mut self, on: bool) -> Result<&'a [u8], Bad> {
        let from = *self;
        let count = self.varint()?;
        if count > 0 && !on {
            return Err(Bad::Fields);
        }
        for _ in 0..count {
            let mut r = *self;
            if r.varint()? == 0 {
                return Err(Bad::Fields);
            }
            self.steps()?;
        }
        Ok(self.since(from))
    }

    /// A read's operands, by its form (SHAPES 10.1 call 6).
    fn operands(&mut self, f: u8) -> Result<&'a [u8], Bad> {
        let from = *self;
        match f {
            form::BY_KEY => {
                for _ in 0..self.varint()? {
                    self.row_key()?;
                }
            }
            form::BY_NUMBER => {
                for _ in 0..self.varint()? {
                    self.varint()?;
                }
            }
            form::PASS => {
                self.varint()?;
                if self.flag()? {
                    self.row_key()?;
                }
            }
            form::COUNT => {}
            form::MARKS => {
                if self.u64()? >> 51 != 0 {
                    return Err(Bad::TooBig);
                }
            }
            // The sketch's forms (sketches/two-methods): 6 rows at the log
            // end by key; 7 a partition at the log end; 8 a partition as of
            // the last take.
            6 | 9 => {
                for _ in 0..self.varint()? {
                    self.row_key()?;
                }
            }
            7 | 8 | 10 => self.row_key()?,
            // 11: many reads, each its form and its key.
            11 => {
                for _ in 0..self.varint()? {
                    self.u8()?;
                    self.row_key()?;
                }
            }
            _ => return Err(Bad::Form),
        }
        Ok(self.since(from))
    }
}

/// A frame event in its pointer form, after its link: the count, at least
/// 1, the list as a read-back's (each step up at least 1), then the frame
/// with its batches left out, at least its header, whose length says at
/// least [`crate::batch::EMPTY`] bytes more for each batch named than are
/// left.
fn pointed<'a>(link: u32, b: &mut Reader<'a>) -> Result<Event<'a>, Bad> {
    let (count, rows, frame) = pointed_parts(b)?;
    Ok(Event::Pointed { link, count, rows, frame })
}

/// The count, the list and the frame of a pointer form, as [`pointed`]
/// reads them.
fn pointed_parts<'a>(b: &mut Reader<'a>) -> Result<(u64, &'a [u8], &'a [u8]), Bad> {
    let count = b.varint()?;
    if count == 0 {
        return Err(Bad::EmptyPointer);
    }
    let start = *b;
    let mut at = b.u64()?;
    for _ in 1..count {
        let step = b.varint()?;
        if step == 0 {
            return Err(Bad::EmptyPointer);
        }
        at = at.checked_add(step).ok_or(Bad::TooBig)?;
    }
    let rows = b.since(start);
    let frame = b.take(b.left())?;
    let whole = match frame.get(4..8) {
        Some(&[a, c, d, e]) => u64::from(u32::from_le_bytes([a, c, d, e])) + u64::from(FRAME_HEAD),
        _ => return Err(Bad::NotOneFrame),
    };
    let least = count.checked_mul(u64::from(crate::batch::EMPTY)).and_then(|n| n.checked_add(len64(frame)));
    if least.is_none_or(|n| n > whole) {
        return Err(Bad::NotOneFrame);
    }
    Ok((count, rows, frame))
}

/// How many messages the frame of a [`Event::PartPointed`] holds, walked as
/// it stands: a message on `list` that is an `APPEND` by its entries and its
/// context (its batches are not there), any other by its length. `None`
/// where the walk cannot go on.
fn pointed_messages(frame: &[u8], list: &[u8]) -> Option<u64> {
    let mut named = Named::Listed(rising(list).peekable());
    let mut r = Reader::new(frame.get(crate::num::ix64(u64::from(FRAME_HEAD))..)?);
    let mut place = 0;
    while !r.is_done() {
        let verb = r.u8().ok()?;
        let flags = r.u8().ok()?;
        let len = u64::from(r.u32().ok()?);
        if named.names(place) && verb == crate::frame::APPEND {
            r.take(APPEND_FIELDS).ok()?;
            for _ in 0..r.varint().ok()? {
                r.take(8).ok()?;
                r.u8().ok()?;
            }
            if flags & crate::raft::CONTEXT != 0 {
                let c = r.varint().ok()?;
                r.take(c).ok()?;
            }
        } else {
            r.take(len).ok()?;
        }
        place += 1;
    }
    Some(place)
}

/// How many whole messages a frame holds, walked by their lengths from
/// its header; where the walk cannot go on, it stops.
#[must_use]
pub fn messages(frame: &[u8]) -> u64 {
    let Some(body) = frame.get(crate::num::ix64(u64::from(FRAME_HEAD))..) else { return 0 };
    let mut r = Reader::new(body);
    let mut n = 0;
    while !r.is_done() {
        let (Ok(_), Ok(_), Ok(len)) = (r.u8(), r.u8(), r.u32()) else { return n };
        if r.take(u64::from(len)).is_err() {
            return n;
        }
        n += 1;
    }
    n
}

/// A strictly rising list of `varint`s, at least `least` long, each below
/// `below` when it is given: its bytes, or `bad`.
fn rising_list<'a>(b: &mut Reader<'a>, least: u64, below: Option<u64>, bad: Bad) -> Result<&'a [u8], Bad> {
    let start = *b;
    let count = b.varint()?;
    if count < least {
        return Err(bad);
    }
    let mut last: Option<u64> = None;
    for _ in 0..count {
        let n = b.varint()?;
        if last.is_some_and(|l| n <= l) || below.is_some_and(|w| n >= w) {
            return Err(bad);
        }
        last = Some(n);
    }
    Ok(b.since(start))
}

/// A list of sessions: a count, then each a `u64`.
fn session_list<'a>(b: &mut Reader<'a>) -> Result<&'a [u8], Bad> {
    let start = *b;
    for _ in 0..b.varint()? {
        b.u64()?;
    }
    Ok(b.since(start))
}

/// A hand-off's form and body (kind 23).
fn hand_body<'a>(b: &mut Reader<'a>, keys: &mut Keys) -> Result<Hand<'a>, Bad> {
    let group = |b: &mut Reader<'a>| -> Result<u16, Bad> {
        let g = b.u16()?;
        if g > 1 {
            return Err(Bad::HandOff);
        }
        Ok(g)
    };
    Ok(match b.u8()? {
        hand::LEADER => {
            let resource = b.varint()?;
            let id = b.id16()?;
            let g = group(b)?;
            Hand::Leader { resource, group: Group { resource: id, group: g }, term: b.varint()?, leader: b.varint()? }
        }
        hand::COMING => Hand::Coming { resource: b.varint()?, sessions: session_list(b)? },
        hand::HELD => Hand::Held { resource: b.varint()?, sessions: session_list(b)? },
        hand::LAPSES => Hand::Lapses { lapsed: session_list(b)?, waiting: session_list(b)? },
        hand::HALF => {
            let resource = b.varint()?;
            let first = b.u16()?;
            let len = b.varint()?;
            let g = group(b)?;
            if b.take(4)? != [0; 4] {
                return Err(Bad::HandOff);
            }
            Hand::Half { resource, first, len, group: g, leader: b.varint()?, rows: b.varint()? }
        }
        hand::FRESH_HALF => Hand::FreshHalf { resource: b.varint()?, point: b.varint()?, ended: b.flag()? },
        hand::APPLIED => {
            let resource = b.varint()?;
            Hand::Applied { resource, sessions: session_list(b)?, applied: b.flag()? }
        }
        hand::GONE => Hand::Gone { resource: b.varint()? },
        hand::DROPPED => Hand::Dropped { link: b.u32()?, sub: b.varint()? },
        hand::OPEN => match b.u8()? {
            1 => {
                let resource = b.varint()?;
                let g = group(b)?;
                Hand::Open { resource, group: g, name: b.text()?, options: b.value(keys)? }
            }
            2 => Hand::Close { resource: b.varint()? },
            _ => return Err(Bad::HandOff),
        },
        hand::FRESH => Hand::Fresh { resource: b.varint()?, point: b.varint()? },
        hand::GATHER => Hand::Gather,
        _ => return Err(Bad::HandOff),
    })
}

/// The messages of a frame a pointer form names the batches of: every
/// one (kind 1), or those whose places a rising list holds (kind 25).
#[derive(Clone, Debug)]
enum Named<'a> {
    Every,
    Listed(core::iter::Peekable<Rising<'a>>),
}

impl Named<'_> {
    /// Whether the message at `place` is named; asked of each place in
    /// turn, from 0.
    fn names(&mut self, place: u64) -> bool {
        match self {
            Named::Every => true,
            Named::Listed(list) => {
                while list.next_if(|&p| p < place).is_some() {}
                list.next_if_eq(&place).is_some()
            }
        }
    }
}

/// Each batch of a frame's `APPEND`s that `named` names, as offsets into
/// the whole frame, in order: a loose walk of its messages by their
/// lengths, as the frame's checksum's ([`crate::frame::body_crc`]). Where
/// the walk cannot go on, it stops.
fn batch_spans(frame: &[u8], mut named: Named<'_>, mut on: impl FnMut(u64, u64)) {
    let Some(body) = frame.get(crate::num::ix64(u64::from(FRAME_HEAD))..) else { return };
    let mut r = Reader::new(body);
    let mut place = 0;
    while !r.is_done() {
        let mut w = r;
        let (Ok(verb), Ok(_), Ok(len)) = (w.u8(), w.u8(), w.u32()) else { return };
        let Ok(b) = w.take(u64::from(len)) else { return };
        if named.names(place) && verb == crate::frame::APPEND {
            let at = u64::from(FRAME_HEAD) + len64(body) - w.left() - len64(b);
            crate::raft::batches(b, |start, end| on(at + start, at + end));
        }
        place += 1;
        r = w;
    }
}

/// Puts `frame` with each batch its `APPEND`s carry left out into `out`:
/// the bytes [`Event::Pointed`] holds. How many batches it left out.
pub fn leave_out(frame: &[u8], out: &mut Vec<u8>) -> u64 {
    leave_out_named(frame, Named::Every, out)
}

/// Puts `frame` with each batch left out that the `APPEND`s among the
/// messages on `list` carry, a rising list of places from 0
/// ([`put_rising`]), into `out`: the bytes [`Event::PartPointed`] holds
/// (spec/SHELL.md 2.15, as built at HT2, pick 7). The batches of the
/// messages not on the list stay in. How many batches it left out.
pub fn leave_out_listed(frame: &[u8], list: &[u8], out: &mut Vec<u8>) -> u64 {
    leave_out_named(frame, Named::Listed(rising(list).peekable()), out)
}

fn leave_out_named(frame: &[u8], named: Named<'_>, out: &mut Vec<u8>) -> u64 {
    let mut done = 0;
    let mut count = 0;
    batch_spans(frame, named, |start, end| {
        out.extend_from_slice(frame.get(crate::num::ix64(done)..crate::num::ix64(start)).unwrap_or(&[]));
        done = end;
        count += 1;
    });
    out.extend_from_slice(frame.get(crate::num::ix64(done)..).unwrap_or(&[]));
    count
}

/// Puts the frame of an [`Event::Pointed`] back together into `out`: its
/// bytes, each type 1 entry of an `APPEND` followed by the batch `batch`
/// gives for the next row of `rows` (the event's list). It walks the
/// messages by their lengths, an `APPEND`'s by its entries, since its
/// batches are not there.
///
/// # Errors
/// [`Bad::NotOneFrame`] when the bytes do not walk so, when `batch` has no
/// batch for a row, when a batch given is shorter than its length field
/// says or not that long, or when rows are left over or run out.
pub fn put_back<'b>(
    frame: &[u8],
    rows: &[u8],
    batch: impl FnMut(u64) -> Option<&'b [u8]>,
    out: &mut Vec<u8>,
) -> Result<(), Bad> {
    put_back_named(frame, Named::Every, rows, batch, out)
}

/// Puts the frame of an [`Event::PartPointed`] back together into `out`,
/// as [`put_back`] does, but for the `APPEND`s among the messages on
/// `list` alone (its places, [`put_rising`]): every other message is
/// there whole, its batches in it (spec/SHELL.md 2.15, as built at HT2,
/// pick 7).
///
/// # Errors
/// As [`put_back`]'s.
pub fn put_back_listed<'b>(
    frame: &[u8],
    list: &[u8],
    rows: &[u8],
    batch: impl FnMut(u64) -> Option<&'b [u8]>,
    out: &mut Vec<u8>,
) -> Result<(), Bad> {
    put_back_named(frame, Named::Listed(rising(list).peekable()), rows, batch, out)
}

fn put_back_named<'b>(
    frame: &[u8],
    mut named: Named<'_>,
    rows: &[u8],
    mut batch: impl FnMut(u64) -> Option<&'b [u8]>,
    out: &mut Vec<u8>,
) -> Result<(), Bad> {
    let bad = |_| Bad::NotOneFrame;
    let mut list = chains(rows);
    let mut r = Reader::new(frame);
    out.extend_from_slice(r.take(u64::from(FRAME_HEAD)).map_err(bad)?);
    let mut place = 0;
    while !r.is_done() {
        let head = r;
        let verb = r.u8().map_err(bad)?;
        r.u8().map_err(bad)?;
        let len = u64::from(r.u32().map_err(bad)?);
        out.extend_from_slice(r.since(head));
        let this = place;
        place += 1;
        if !named.names(this) || verb != crate::frame::APPEND {
            out.extend_from_slice(r.take(len).map_err(bad)?);
            continue;
        }
        // The message's bytes so far, as the whole frame holds them.
        let from = len64(out);
        let start = r;
        r.take(APPEND_FIELDS).map_err(bad)?;
        let n = r.varint().map_err(bad)?;
        out.extend_from_slice(r.since(start));
        for _ in 0..n {
            let e = r;
            r.take(8).map_err(bad)?;
            let kind = r.u8().map_err(bad)?;
            out.extend_from_slice(r.since(e));
            if kind == 1 {
                let b = list.next().and_then(&mut batch).ok_or(Bad::NotOneFrame)?;
                let said = b.get(..4).map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]));
                if said.is_none_or(|l| u64::from(l) != len64(b)) {
                    return Err(Bad::NotOneFrame);
                }
                out.extend_from_slice(b);
            }
        }
        let put = len64(out) - from;
        let rest = len.checked_sub(put).ok_or(Bad::NotOneFrame)?;
        out.extend_from_slice(r.take(rest).map_err(bad)?);
    }
    if list.next().is_some() {
        return Err(Bad::NotOneFrame);
    }
    Ok(())
}

/// An event's body of kind `k`, from `b`, which holds the body and nothing
/// else. A loop over a count reads one item a turn, each two bytes or more
/// but a row number's one, so a count past the bytes left ends in a
/// refusal, never in a long loop.
fn body<'a>(k: u8, b: &mut Reader<'a>, keys: &mut Keys) -> Result<Event<'a>, Bad> {
    Ok(match k {
        kind::FRAME => {
            let link = b.u32()?;
            if link & POINTED != 0 {
                return pointed(link & !POINTED, b);
            }
            let frame = b.take(b.left())?;
            // SHAPES 7.1 field 4, the body length, sits at bytes 4 to 8.
            let whole = match frame.get(4..8) {
                Some(&[a, c, d, e]) => u64::from(u32::from_le_bytes([a, c, d, e])) + u64::from(FRAME_HEAD),
                _ => return Err(Bad::NotOneFrame),
            };
            if len64(frame) != whole {
                return Err(Bad::NotOneFrame);
            }
            Event::Frame { link, frame }
        }
        kind::POINTER => Event::Pointer(b.pointer(false)?),
        kind::TICK => Event::Tick { steady_ns: b.u64()?, wall_ms: b.u64()? },
        kind::FSYNC => Event::Fsync { durable: b.u64()? },
        kind::STORE => Event::Store { call: b.varint()?, code: b.u8()? },
        kind::BOOT => {
            let (first, last, end) = (b.u64()?, b.u64()?, b.flag()?);
            if first > last {
                return Err(Bad::Boot);
            }
            Event::Boot { first, last, end }
        }
        kind::BAD_BATCH => Event::BadBatch { group: b.group()?, offset: b.u64()? },
        kind::HAND_IN => Event::HandIn(b.take(b.left())?),
        kind::LINK_UP => Event::LinkUp { link: b.u32()?, hello: b.take(b.left())? },
        kind::LINK_DOWN => Event::LinkDown { link: b.u32()? },
        kind::TAKE => Event::Take { room: b.varint()? },
        kind::LISTEN => {
            let resource = b.varint()?;
            let on = b.flag()?;
            Event::Listen { resource, on, fields: b.fields(on)? }
        }
        kind::READ => {
            let resource = b.varint()?;
            let room = b.varint()?;
            let form = b.u8()?;
            Event::Read { resource, room, form, operands: b.operands(form)? }
        }
        kind::OPEN => match b.u8()? {
            1 => Event::Open { name: b.text()?, options: b.value(keys)? },
            2 => Event::Close { resource: b.varint()? },
            _ => return Err(Bad::OpenCode),
        },
        kind::DRAIN => Event::Drain { room: b.varint()? },
        kind::HEALTH => Event::Health { room: b.varint()? },
        kind::DIGEST => Event::Digest { inputs: b.u64()?, digest: b.u64()? },
        kind::SUB => {
            let link = b.u32()?;
            let message = b.take(b.left())?;
            // SHAPES 7.2: verb, flags, then the body's length, a `u32`.
            let whole = match message {
                &[verb, _, a, c, d, e, ..] if verb == VERB_SUB || verb == VERB_END => {
                    u64::from(u32::from_le_bytes([a, c, d, e])) + u64::from(MESSAGE_HEAD)
                }
                _ => return Err(Bad::NotOneMessage),
            };
            if len64(message) != whole {
                return Err(Bad::NotOneMessage);
            }
            Event::Sub { link, message }
        }
        kind::SENT => Event::Sent { link: b.u32()?, count: b.varint()? },
        kind::LOG => {
            let link = b.u32()?;
            let sub = b.varint()?;
            match b.u8()? {
                log::FROM => Event::LogFrom { link, sub, first: b.varint()?, cut: b.cut()? },
                log::PAST => {
                    let index = b.varint()?;
                    let entry = b.pointer(true)?;
                    if entry.count > 1 {
                        return Err(Bad::LogRead);
                    }
                    Event::Past { link, sub, index, entry }
                }
                log::BACK => {
                    if link != 0 || sub != 0 {
                        return Err(Bad::LogRead);
                    }
                    let group = b.group()?;
                    let first = b.varint()?;
                    let count = b.varint()?;
                    if count == 0 {
                        return Err(Bad::LogRead);
                    }
                    first.checked_add(count - 1).ok_or(Bad::TooBig)?;
                    Event::Back { group, first, count, rows: b.chains(count)? }
                }
                _ => return Err(Bad::LogRead),
            }
        }
        kind::FRESH => Event::Fresh { resource: b.varint()? },
        kind::HAND => Event::Hand(hand_body(b, keys)?),
        kind::CALL => {
            let call = b.u8()?;
            let k = call_kind(call).ok_or(Bad::Call)?;
            if k == kind::TAKE {
                let start = *b;
                b.varint()?;
                let input = b.since(start);
                Event::Called { call, input, threads: rising_list(b, 0, None, Bad::Call)? }
            } else {
                let input = b.take(b.left())?;
                let mut i = Reader::new(input);
                body(k, &mut i, keys)?;
                if !i.is_done() {
                    return Err(Bad::Trailing);
                }
                Event::Called { call, input, threads: &[] }
            }
        }
        kind::PART => {
            let link = b.u32()?;
            if link & POINTED != 0 {
                let list = rising_list(b, 1, None, Bad::Part)?;
                let (count, rows, frame) = pointed_parts(b)?;
                // The list is held to what the plain form's is (SHAPES 10.4):
                // each place below the frame's count of messages, and not
                // every message. The frame has its batches left out, so its
                // messages are counted by walking it as it stands.
                let n = pointed_messages(frame, list).ok_or(Bad::NotOneFrame)?;
                let last = rising(list).last();
                if last.is_none_or(|l| l >= n) || rising(list).count() as u64 == n {
                    return Err(Bad::Part);
                }
                return Ok(Event::PartPointed { link: link & !POINTED, list, count, rows, frame });
            }
            let mut ahead = *b;
            rising_list(&mut ahead, 1, None, Bad::Part)?;
            let frame = ahead.take(ahead.left())?;
            let whole = match frame.get(4..8) {
                Some(&[a, c, d, e]) => u64::from(u32::from_le_bytes([a, c, d, e])) + u64::from(FRAME_HEAD),
                _ => return Err(Bad::NotOneFrame),
            };
            if len64(frame) != whole {
                return Err(Bad::NotOneFrame);
            }
            let n = messages(frame);
            let list = rising_list(b, 1, Some(n), Bad::Part)?;
            if rising(list).count() as u64 == n {
                return Err(Bad::Part);
            }
            Event::Part { link, list, frame: b.take(b.left())? }
        }
        _ => return Err(Bad::Kind),
    })
}

/// A tape read whole and strictly by [`read`]: its header, its events'
/// bytes, and how many bytes of a torn last event were cut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Read<'a> {
    /// The header.
    pub header: Header,
    /// Every whole event, each already read strictly.
    pub events: &'a [u8],
    /// How many bytes at the end were a torn last event, and cut.
    pub torn: u64,
}

/// Where a tape was refused, and why.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Refusal {
    /// The byte offset in the file where the header, or the event, that is
    /// wrong starts.
    pub at: u64,
    /// What was wrong.
    pub why: Bad,
}

/// Reads a tape file whole and strictly: the header, then every event. A
/// torn last event is cut and counted ([`Read::torn`]); any other wrong
/// byte refuses the tape, saying where.
///
/// # Errors
/// A [`Refusal`]: the offset of the header or event that is wrong, and why.
pub fn read(bytes: &[u8]) -> Result<Read<'_>, Refusal> {
    let mut r = Reader::new(bytes);
    let header = r.tape_header().map_err(|why| Refusal { at: 0, why })?;
    let start = r;
    loop {
        let at = len64(bytes) - r.left();
        if r.is_done() {
            return Ok(Read { header, events: r.since(start), torn: 0 });
        }
        match r.tape_event() {
            Ok(_) => {}
            Err(Bad::Field(Refused::PastEnd)) if torn_here(r) => {
                return Ok(Read { header, events: r.since(start), torn: r.left() });
            }
            Err(why) => return Err(Refusal { at, why }),
        }
    }
}

/// Whether an event whose read ran past the end of its bytes is torn: the
/// file ends inside its length or its body. The event's read already took
/// its kind (one SHAPES gives) and refused a length past its shortest form,
/// so only this is left to ask. A body that is all there but ends inside
/// one of its fields is no torn event: it is whole and wrong.
fn torn_here(mut r: Reader<'_>) -> bool {
    let _kind = r.u8();
    r.varint().map_or(true, |len| r.left() < len)
}

impl<'a> Read<'a> {
    /// The events, in order. They were read strictly by [`read`], so this
    /// walks them by their lengths.
    #[must_use]
    pub const fn iter(&self) -> Events<'a> {
        Events(Reader::new(self.events))
    }
}

/// The events of a [`Read`], in order.
#[derive(Clone, Copy, Debug)]
pub struct Events<'a>(Reader<'a>);

impl<'a> Iterator for Events<'a> {
    type Item = Event<'a>;

    fn next(&mut self) -> Option<Event<'a>> {
        self.0.tape_event().ok()
    }
}

/// FNV-1a 64, running: the hash `slot` takes of a partition
/// ([`crate::slot::fnv1a64`]), fed a piece at a time. The kernel folds a
/// step's effects into it for the tape's digest (RECORDER 2.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fnv(u64);

impl Fnv {
    /// The hash of no bytes.
    #[must_use]
    pub const fn new() -> Self {
        Fnv(0xcbf2_9ce4_8422_2325)
    }

    /// Folds `bytes` in.
    pub fn fold(&mut self, bytes: &[u8]) {
        self.0 = bytes.iter().fold(self.0, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3));
    }

    /// Folds `v` in as its eight bytes, least significant first.
    pub fn fold_u64(&mut self, v: u64) {
        self.fold(&v.to_le_bytes());
    }

    /// The hash so far.
    #[must_use]
    pub const fn value(&self) -> u64 {
        self.0
    }
}

impl Default for Fnv {
    fn default() -> Self {
        Self::new()
    }
}
