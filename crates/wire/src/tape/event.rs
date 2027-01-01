//! An event (SHAPES 10.4, kinds of 11.10): its fields, its length and its
//! writer. What a call of the line puts on the tape is here too.

use alloc::vec::Vec;

use super::hands::{put_hand, Hand};
use super::{gave, kind, POINTED};
use crate::line::call;
use crate::num::{len64, put_u16, put_u32, put_u64, put_varint, varint_len};
use crate::text::put_text;

/// One event of a tape: an input the kernel stepped on, or one of the few
/// that are none ([`kind::is_input`]).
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
    /// Kind 1 in its pointer form (SHAPES 10.4, kind 1): a member frame
    /// whose batches the step wrote as journal rows, each left out and
    /// named by its row. On the tape the link has bit 31 set
    /// ([`POINTED`]); here it is the link's number, bit 31 clear.
    Pointed {
        /// The link's number, bit 31 clear.
        link: u32,
        /// How many batches were left out, at least 1.
        count: u64,
        /// Each left-out batch's row by the thread's own number, a strictly
        /// rising list in the frame's order, as [`Event::Back`]'s ([`chains`](super::chains)).
        rows: &'a [u8],
        /// The frame's bytes with each named batch left out
        /// ([`leave_out`](super::leave_out)); [`put_back`](super::put_back) makes it whole again.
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
    /// Kind 4: an fsync done.
    Fsync {
        /// The durable mark: the thread's own number of the last row the
        /// flush covers.
        durable: u64,
    },
    /// Kind 5: a store call done, its answer to the Node that asked
    /// (spec/HEAL.md 2.3).
    Store {
        /// Call 8's resource number.
        resource: u64,
        /// 1 written, 2 stored, 3 kept, 5 marked, 6 looked for its mark.
        form: u8,
        /// The candidate written, the id the store holds, or the id kept or
        /// marked; for form 6, 0 when the id has no mark.
        id: [u8; 16],
    },
    /// Kind 6: one piece of the rows a restore read. The rows are in the
    /// log.
    Boot {
        /// The group the restore names; under `one`, whose restore is of
        /// both, group 0.
        group: Group,
        /// The piece's first chain number.
        first: u64,
        /// Its last; one below `first` in a piece with no row.
        last: u64,
        /// What comes after it.
        end: Ends,
    },
    /// Kind 7: a bad batch found, named as its row's head names it, as
    /// `REPAIR` names it (spec/HEAL.md 2.12).
    BadBatch {
        /// Its group.
        group: Group,
        /// The batch's index.
        index: u64,
        /// The batch's term.
        term: u64,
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
    /// Kind 14, close: call 8 closing a resource whose table was dropped
    /// (spec/DROP.md 2).
    Dropped {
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
        /// 4,096 ([`cut`](super::cut)); a count of 0 when the log was never cut.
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
        /// Its batch in the journal: a count of 1, or of 0 with a
        /// first chain number of 0 for an entry that holds none.
        entry: Pointer,
    },
    /// Kind 21, form 4: Raft's read-back of a group's entries below the
    /// memory floor (spec/SHELL.md 2.6). Its link and sub number are 0 on
    /// the tape and not kept here.
    Back {
        /// The group.
        group: Group,
        /// The first entry's index.
        first: u64,
        /// How many entries, at least 1.
        count: u64,
        /// Each entry's row by its chain number, a strictly rising list:
        /// the first a `u64`, then each next as a `varint` step up from the
        /// one before ([`chains`](super::chains)).
        rows: &'a [u8],
    },
    /// Kind 22: a fresh point (call 9), by the resource's number.
    Fresh {
        /// The resource's number.
        resource: u64,
    },
    /// Kind 28: questions of steps (call 10).
    Step {
        /// The resource's number.
        resource: u64,
        /// The group whose leader is asked.
        group: u16,
        /// The caller's buffer's size.
        room: u64,
        /// The questions, back to back (SHAPES 10.2).
        asks: &'a [u8],
    },
    /// Kind 23: a hand-off, under `group`.
    Hand(Hand<'a>),
    /// Kind 24: a line call recorded whole on the front thread, under
    /// `group` (`input-recorder.6`).
    Called {
        /// The call's number, 1 to 10 (SHAPES 10.1).
        call: u8,
        /// Its input as SHAPES 10.1 gives it: the body of its own kind's
        /// event ([`call_kind`], [`called`](super::called)); for a take, its buffer's size.
        input: &'a [u8],
        /// For a take, the threads it gathered from, a strictly rising
        /// list ([`put_rising`](super::put_rising)); empty for every other call.
        threads: &'a [u8],
    },
    /// Kind 25: a frame of which the thread takes some messages, not all,
    /// under `group` (`input-recorder.2`).
    Part {
        /// The link's number.
        link: u32,
        /// The places of the messages the thread takes, from 0, a strictly
        /// rising list ([`put_rising`](super::put_rising)), at least one and not every one.
        list: &'a [u8],
        /// How many messages the whole frame holds.
        of: u64,
        /// The frame's 12-byte header as it came, then the messages taken
        /// alone ([`part_of`](super::part_of)).
        part: &'a [u8],
    },
    /// Kind 25 in its pointer form: as kind 1's ([`Event::Pointed`]), over
    /// the part.
    PartPointed {
        /// The link's number, bit 31 clear.
        link: u32,
        /// The places of the messages the thread takes ([`Event::Part`]).
        list: &'a [u8],
        /// How many messages the whole frame holds.
        of: u64,
        /// How many batches were left out, at least 1.
        count: u64,
        /// Each left-out batch's row, as [`Event::Pointed`]'s.
        rows: &'a [u8],
        /// The part ([`Event::Part`]) with each batch left out.
        part: &'a [u8],
    },
    /// Kind 26: free space posted to the thread (spec/HEAL.md 2.11).
    Free {
        /// The disk's free space, in bytes.
        free: u64,
        /// The bytes of this thread's rows written since its last post.
        written: u64,
        /// The reserve's size, in bytes.
        reserve: u64,
        /// The disk's kernel threads that hold groups.
        threads: u32,
        /// The disk's snapshot room, in bytes: its threads' largest.
        room: u64,
    },
    /// Kind 27: a seal held, with no body. It stands just before the input
    /// it holds, whose step seals nothing at its end (spec/SHELL.md 2.2).
    Held,
    /// Kind 29, form 1: one step of the save of a group's rows
    /// (spec/HEAL.md 2.10).
    Save {
        /// The group.
        group: Group,
        /// Whether it begins a save, any under way dropped.
        begins: bool,
    },
    /// Kind 29, form 2: a run of a saved rows file, which a take loads
    /// before its log lines. The bytes are the file's.
    Load {
        /// The group.
        group: Group,
        /// The file: the hold number, the server start's word and the
        /// index its name gives (spec/DISK.md 2.7).
        file: (u64, u64, u64),
        /// 1 the head, 2 one or more whole row blocks, 3 the tables.
        part: u8,
        /// The run's first byte in the file.
        at: u64,
        /// How many bytes it has, at least 1.
        len: u64,
    },
    /// Kind 30: what a line call that gave anything gave the main thread,
    /// on the front thread. It is no input.
    Gave {
        /// The call's number: a take's, a read's, an open's or a step's.
        call: u8,
        /// What it gave: how many bytes it filled, or the number of an
        /// open.
        gave: u64,
        /// The bytes it filled, a take's items whole or as a tape keeps
        /// them; none for an open, and when they are left out.
        bytes: Option<&'a [u8]>,
    },
}

impl Event<'_> {
    /// The resource it closes, if it is a close, of a table dropped too.
    #[must_use]
    pub fn closes(&self) -> Option<u64> {
        match self {
            Event::Close { resource } | Event::Dropped { resource } => Some(*resource),
            _ => None,
        }
    }

    /// The size of the buffer a line call fills; none for a call that fills
    /// none, and for a drain, whose caller copies the tape itself.
    #[must_use]
    pub const fn room(&self) -> Option<u64> {
        match self {
            Event::Take { room } | Event::Health { room } | Event::Read { room, .. } | Event::Step { room, .. } => {
                Some(*room)
            }
            _ => None,
        }
    }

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
            Event::Open { .. } | Event::Close { .. } | Event::Dropped { .. } => kind::OPEN,
            Event::Drain { .. } => kind::DRAIN,
            Event::Health { .. } => kind::HEALTH,
            Event::Digest { .. } => kind::DIGEST,
            Event::Sub { .. } => kind::SUB,
            Event::Sent { .. } => kind::SENT,
            Event::LogFrom { .. } | Event::Past { .. } | Event::Back { .. } => kind::LOG,
            Event::Fresh { .. } => kind::FRESH,
            Event::Step { .. } => kind::STEP,
            Event::Hand(_) => kind::HAND,
            Event::Called { .. } => kind::CALL,
            Event::Part { .. } | Event::PartPointed { .. } => kind::PART,
            Event::Free { .. } => kind::FREE,
            Event::Held => kind::HELD,
            Event::Save { .. } | Event::Load { .. } => kind::SAVE,
            Event::Gave { .. } => kind::GAVE,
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
            Event::Free { .. } => 36,
            Event::Boot { .. } => GROUP + 17,
            Event::Store { resource, .. } => v(*resource) + 17,
            Event::BadBatch { .. } => GROUP + 16,
            Event::HandIn(b) => len64(b),
            Event::Open { name, options } => {
                let n = len64(name.as_bytes());
                1 + v(n) + n + len64(options)
            }
            Event::Close { resource } | Event::Dropped { resource } => 1 + v(*resource),
            Event::Fresh { resource } => v(*resource),
            Event::Step { resource, room, asks, .. } => v(*resource) + 2 + v(*room) + len64(asks),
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
            Event::Part { list, of, part, .. } => 4 + len64(list) + v(*of) + len64(part),
            Event::PartPointed { list, of, count, rows, part, .. } => {
                4 + len64(list) + v(*of) + v(*count) + len64(rows) + len64(part)
            }
            Event::Held => 0,
            Event::Save { .. } => 1 + GROUP + 1,
            Event::Load { len, .. } => 1 + GROUP + 24 + 1 + 8 + v(*len),
            Event::Gave { call, gave, bytes } => 1 + v(*gave) + gave::body_len(*call, *bytes),
        }
    }
}

/// Appends one event: its kind, its length, its body. It writes what it is
/// given; the reader is the check ([`Reader::tape_event`](crate::Reader::tape_event)).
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
        Event::Free { free, written, reserve, threads, room } => {
            put_u64(out, *free);
            put_u64(out, *written);
            put_u64(out, *reserve);
            put_u32(out, *threads);
            put_u64(out, *room);
        }
        Event::Boot { group, first, last, end } => {
            put_group(out, group);
            put_u64(out, *first);
            put_u64(out, *last);
            out.push(*end as u8);
        }
        Event::Store { resource, form, id } => {
            put_varint(out, *resource);
            out.push(*form);
            out.extend_from_slice(id);
        }
        Event::BadBatch { group, index, term } => {
            put_group(out, group);
            put_u64(out, *index);
            put_u64(out, *term);
        }
        Event::HandIn(b) => out.extend_from_slice(b),
        Event::Open { name, options } => {
            out.push(1);
            put_text(out, name);
            out.extend_from_slice(options);
        }
        Event::Close { resource } | Event::Dropped { resource } => {
            out.push(2 + u8::from(matches!(e, Event::Dropped { .. })));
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
        Event::Step { resource, group, room, asks } => {
            put_varint(out, *resource);
            put_u16(out, *group);
            put_varint(out, *room);
            out.extend_from_slice(asks);
        }
        Event::Hand(h) => put_hand(out, h),
        Event::Called { call, input, threads } => {
            out.push(*call);
            out.extend_from_slice(input);
            out.extend_from_slice(threads);
        }
        Event::Part { link, list, of, part } => {
            put_u32(out, *link);
            out.extend_from_slice(list);
            put_varint(out, *of);
            out.extend_from_slice(part);
        }
        Event::PartPointed { link, list, of, count, rows, part } => {
            put_u32(out, *link | POINTED);
            out.extend_from_slice(list);
            put_varint(out, *of);
            put_varint(out, *count);
            out.extend_from_slice(rows);
            out.extend_from_slice(part);
        }
        Event::Held => {}
        Event::Save { group, begins } => {
            out.push(1);
            put_group(out, group);
            out.push(u8::from(*begins));
        }
        Event::Load { group, file: (hold, word, index), part, at, len } => {
            out.push(2);
            put_group(out, group);
            for n in [hold, word, index] {
                put_u64(out, *n);
            }
            out.push(*part);
            put_u64(out, *at);
            put_varint(out, *len);
        }
        Event::Gave { call, gave, bytes } => {
            out.push(*call);
            put_varint(out, *gave);
            gave::put_body(out, *call, *bytes);
        }
    }
}

/// The tape kind whose body a line call's input is (SHAPES 10.1's call
/// numbers to 10.4's kinds), for kind 24; none for a number past 10 or 0.
#[must_use]
pub const fn call_kind(number: u8) -> Option<u8> {
    match number {
        call::HAND_IN => Some(kind::HAND_IN),
        call::TAKE => Some(kind::TAKE),
        call::SUB => Some(kind::SUB),
        call::HEALTH => Some(kind::HEALTH),
        call::DRAIN => Some(kind::DRAIN),
        call::READ => Some(kind::READ),
        call::LISTEN => Some(kind::LISTEN),
        call::OPEN => Some(kind::OPEN),
        call::FRESH => Some(kind::FRESH),
        call::STEP => Some(kind::STEP),
        _ => None,
    }
}

/// A line call's number (SHAPES 10.1) for an event of a line kind, the
/// inverse of [`call_kind`]; none for an event of another kind.
#[must_use]
pub const fn kind_call(kind: u8) -> Option<u8> {
    match kind {
        kind::HAND_IN => Some(call::HAND_IN),
        kind::TAKE => Some(call::TAKE),
        kind::SUB => Some(call::SUB),
        kind::HEALTH => Some(call::HEALTH),
        kind::DRAIN => Some(call::DRAIN),
        kind::READ => Some(call::READ),
        kind::LISTEN => Some(call::LISTEN),
        kind::OPEN => Some(call::OPEN),
        kind::FRESH => Some(call::FRESH),
        kind::STEP => Some(call::STEP),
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

/// What comes after a piece of a restore (kind 6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Ends {
    /// More rows that were there as it was read.
    More = 0,
    /// Nothing: it is the last.
    Last = 1,
    /// What the table's holder writes from now on: with it, a server that
    /// waits for the table has every row that was there (spec/DISK.md 2.13).
    Now = 2,
}

/// A group (SHAPES 2): the resource id, then the group number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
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

pub(super) fn put_group(out: &mut Vec<u8>, g: &Group) {
    out.extend_from_slice(&g.resource);
    put_u16(out, g.group);
}

pub(super) fn put_pointer(out: &mut Vec<u8>, p: &Pointer) {
    put_u64(out, p.first);
    put_varint(out, p.count);
}

/// A log read's form (SHAPES 10.4, kind 21).
pub mod log {
    /// Where the log starts: `LogFrom`.
    pub const FROM: u8 = 1;
    /// One entry: `Past`.
    pub const PAST: u8 = 2;
    /// Raft's read-back: a group's entries by their rows.
    pub const BACK: u8 = 4;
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
