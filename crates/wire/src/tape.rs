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
//! bytes (`input-recorder.3`). In slice 1a the pointers are a Raft fact's
//! entries (kind 18) and a log read's entry (kind 21), into the stand-in
//! journal the world keeps. Since step H4c a member frame whose batches the
//! step wrote as rows goes on in its pointer form (SHAPES 10.4, kind 1):
//! the link with bit 31 set ([`POINTED`]), the list of rows as a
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
//! **A Raft fact** (kind 18, a stand-in of slice 1a). Three facts carry
//! entries, as the kernel's door takes them: an entry to apply (one batch at
//! most), gained (its tail) and dropped (the tail that remains). Gained and
//! dropped then list the tail's entries that hold no batch, by index and
//! term, so a replay puts each batch at its index. The other six facts
//! hold no batch: appended, committed, lost, cut, the leader known (code
//! 8, since S3c), which says who this copy now knows leads and in which
//! term, and a read index (code 9, since S5c), which answers a fresh point
//! (call 9).
//!
//! **A log read** (kind 21, since R1b; RECORDER TE9): what Node feeds
//! `flow` from a group's log for a reader below the ring, an input from
//! outside the kernel. Form 1 says where the log starts: its first kept
//! index and each slot's position at the cut below it, the slots strictly
//! rising and each below 4,096, as a cursor holds them, so a cut has one
//! form. Form 2 is one entry: its index and its batch by journal pointer,
//! as inside a Raft fact, a count of 0 with a first chain number of 0 for
//! an entry that holds none, and never more than one batch. A sequence and
//! an index are read as any `varint`: whether they are a version's or the
//! log's is `flow`'s to judge, and a replay must take every input Node was
//! given.
//!
//! The bytes follow SHAPES as stage 0 left it for slice 1a (TE1 to TE8 and
//! 10.1's inputs in bytes), with 10.4's Raft fact and its bounds as
//! commits 8bc236d9 and aae24d1d drew them.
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
    /// A Raft fact, while Raft sits outside the kernel (TE3; 1a only).
    pub const RAFT: u8 = 18;
    /// A local subscription: call 3 (TE2).
    pub const SUB: u8 = 19;
    /// Bytes a link sent (TE2).
    pub const SENT: u8 = 20;
    /// A log read below the ring (TE9, since R1b).
    pub const LOG: u8 = 21;
    /// A fresh point: call 9 (server/DESIGN.md 2.13, since S5c).
    pub const FRESH: u8 = 22;
    /// Go on: the next piece of an apply Node left in pieces (a draft
    /// edit made before step H8; spec/SHELL.md 2.8, "The hop's cuts,
    /// before H8").
    pub const GO_ON: u8 = 23;
    /// The highest kind; every kind from 1 to it is drawn.
    pub const LAST: u8 = 23;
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
/// The count is at least 1: a pointer names rows. Inside a Raft fact only,
/// a count of 0 says the fact holds no batch, and then its first chain
/// number is 0 too, so the fact has one form.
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

/// A Raft fact's code (TE3).
pub mod fact {
    /// Entries appended to this copy's log, by index and term; no batch.
    pub const APPENDED: u8 = 1;
    /// The commit index moved; no batch.
    pub const COMMITTED: u8 = 2;
    /// An entry to apply: one batch, or none for an entry that holds none.
    pub const APPLY: u8 = 3;
    /// Leadership gained, with its tail: its batches, and its entries that
    /// hold none.
    pub const GAINED: u8 = 4;
    /// Leadership lost; no batch.
    pub const LOST: u8 = 5;
    /// A leader's tail dropped: the tail that remains, its batches and its
    /// entries that hold none, folded again as at a gain.
    pub const DROPPED: u8 = 6;
    /// The log cut; no batch.
    pub const CUT: u8 = 7;
    /// The leader this copy now knows, and the term; no batch. Raft gives
    /// it whenever the copy's leader or term changes (SHAPES 10.4).
    pub const LEADER: u8 = 8;
    /// A read index Raft gave this copy, and the fresh point it answers
    /// as the target; no batch (server/DESIGN.md 2.13, since S5c).
    pub const READ: u8 = 9;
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
    /// Kind 18: a Raft fact (TE3; 1a only).
    Raft {
        /// The group the fact is about.
        group: Group,
        /// The fact's code, 1 to 9 ([`fact`]).
        fact: u8,
        /// Its index; 0 when the fact has none.
        index: u64,
        /// Its term; 0 when it has none.
        term: u64,
        /// Its target; 0 when it has none.
        target: u64,
        /// Its batches in the stand-in journal; a count of 0 when it holds
        /// none.
        entries: Pointer,
        /// For gained and dropped, the tail's entries that hold no batch: a
        /// `varint` count, then each its index and term as `varint`s, the
        /// indexes strictly rising and inside the tail ([`no_batch`]). Empty
        /// for the other facts.
        no_batch: &'a [u8],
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
    /// Kind 23: go on, with an empty body: Node steps the next piece of
    /// an apply it left in pieces.
    GoOn,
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
    /// An event kind SHAPES 11.10 does not give: 0, or past [`kind::LAST`].
    Kind,
    /// An event's body with bytes after its fields.
    Trailing,
    /// A frame event that is not one whole frame: shorter than a frame's
    /// header, or not as long as the header's length says.
    NotOneFrame,
    /// A journal pointer with a count of 0 outside a Raft fact, or one of
    /// count 0 with a first chain number other than 0.
    EmptyPointer,
    /// A Raft fact whose code is not 1 to 9; a number the fact has not
    /// ([`fact_numbers`]) other than 0, a target past [`MOST_TARGET`], or an
    /// empty tail's index other than 0; one that holds no batch (appended,
    /// committed, lost, cut, the leader known, a read index) with entries; an entry to apply with more than
    /// one; or a tail's entries with no batch out of order or outside the
    /// tail.
    Fact,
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

/// Whether a Raft fact carries entries, as the kernel's door takes them
/// (SHAPES 10.4): an entry to apply, a gained leader's tail, and the tail
/// that remains after a drop. The other six facts' pointer has a count
/// of 0.
#[must_use]
pub const fn fact_has_entries(code: u8) -> bool {
    matches!(code, fact::APPLY | fact::GAINED | fact::DROPPED)
}

/// The numbers a Raft fact has, `[index, term, target]`, as the kernel's
/// door takes the fact (`kernel::Input`): appended, an entry to apply and
/// gained have an index and a term (gained's index is where its tail
/// starts); committed and cut an index; dropped an index, where its tail
/// starts, and its target, the server a leader transfer goes to as Raft
/// names it, the server's number plus one, 0 for no transfer, so at most
/// 2^32 ([`MOST_TARGET`]); lost none; the leader known its term and its
/// target, the leader this copy now knows, as Raft names it too, 0 for
/// none; a read index its index and, as its target, the number of the
/// fresh point it answers (server/DESIGN.md 2.13), which a life keeps below
/// 2^32 too. A number a fact has not is 0, and so is a tail's index when the
/// tail is empty.
#[must_use]
pub const fn fact_numbers(code: u8) -> [bool; 3] {
    match code {
        fact::APPENDED | fact::APPLY | fact::GAINED => [true, true, false],
        fact::COMMITTED | fact::CUT => [true, false, false],
        fact::DROPPED => [true, false, true],
        fact::LEADER => [false, true, true],
        fact::READ => [true, false, true],
        _ => [false, false, false],
    }
}

/// The most a target can be, a dropped fact's or the leader known's: Raft's
/// id for the last server, its number `u32::MAX` plus one.
pub const MOST_TARGET: u64 = 1 << 32;

/// Whether a Raft fact is a tail, gained or dropped, and so says which of
/// its entries hold no batch.
#[must_use]
pub const fn fact_is_tail(code: u8) -> bool {
    matches!(code, fact::GAINED | fact::DROPPED)
}

/// Appends a tail's entries that hold no batch, for a gained or dropped
/// fact's `no_batch`: their count, then each `(index, term)`.
pub fn put_no_batch(out: &mut Vec<u8>, entries: &[(u64, u64)]) {
    put_varint(out, len64(entries));
    for &(index, term) in entries {
        put_varint(out, index);
        put_varint(out, term);
    }
}

/// The `(index, term)` of each entry in a `no_batch` list read by
/// [`Reader::tape_event`], in order. It walks bytes read strictly before,
/// and gives nothing past a byte it cannot read.
#[must_use]
pub fn no_batch(bytes: &[u8]) -> NoBatch<'_> {
    let mut r = Reader::new(bytes);
    let left = r.varint().unwrap_or(0);
    NoBatch { r, left }
}

/// The entries of a `no_batch` list ([`no_batch`]).
#[derive(Clone, Copy, Debug)]
pub struct NoBatch<'a> {
    r: Reader<'a>,
    left: u64,
}

impl Iterator for NoBatch<'_> {
    type Item = (u64, u64);

    fn next(&mut self) -> Option<(u64, u64)> {
        if self.left == 0 {
            return None;
        }
        self.left -= 1;
        Some((self.r.varint().ok()?, self.r.varint().ok()?))
    }
}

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
            Event::Raft { .. } => kind::RAFT,
            Event::Sub { .. } => kind::SUB,
            Event::Sent { .. } => kind::SENT,
            Event::LogFrom { .. } | Event::Past { .. } | Event::Back { .. } => kind::LOG,
            Event::Fresh { .. } => kind::FRESH,
            Event::GoOn => kind::GO_ON,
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
            Event::GoOn => 0,
            Event::LinkDown { .. } => 4,
            Event::Take { room } | Event::Drain { room } | Event::Health { room } => v(*room),
            Event::Listen { resource, fields, .. } => v(*resource) + 1 + len64(fields),
            Event::Read { resource, room, operands, .. } => v(*resource) + v(*room) + 1 + len64(operands),
            Event::Raft { index, term, target, entries, no_batch, .. } => {
                GROUP + 1 + v(*index) + v(*term) + v(*target) + pointer(entries) + len64(no_batch)
            }
            Event::Sent { count, .. } => 4 + v(*count),
            Event::LogFrom { sub, first, cut, .. } => 4 + v(*sub) + 1 + v(*first) + len64(cut),
            Event::Past { sub, index, entry, .. } => 4 + v(*sub) + 1 + v(*index) + pointer(entry),
            Event::Back { first, count, rows, .. } => 4 + 1 + 1 + GROUP + v(*first) + v(*count) + len64(rows),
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
        Event::Raft { group, fact, index, term, target, entries, no_batch } => {
            put_group(out, group);
            out.push(*fact);
            put_varint(out, *index);
            put_varint(out, *term);
            put_varint(out, *target);
            put_pointer(out, entries);
            out.extend_from_slice(no_batch);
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
        Event::GoOn => {}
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
        if k == 0 || k > kind::LAST {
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

    /// A tail's entries that hold no batch: a count, then each its index
    /// and term, the indexes strictly rising and inside the tail, which runs
    /// from `from` for `batches` places and one a listed entry.
    fn no_batch(&mut self, from: u64, batches: u64) -> Result<&'a [u8], Bad> {
        let start = *self;
        let count = self.varint()?;
        // The tail's last place, `from + places - 1`, must fit a `u64`; it
        // may be `u64::MAX` itself, as a journal pointer's last may.
        let places = batches.checked_add(count).ok_or(Bad::Fact)?;
        let last = from.checked_add(places.saturating_sub(1)).ok_or(Bad::Fact)?;
        // The least index the next entry may have; none past `u64::MAX`.
        let mut next = Some(from);
        for _ in 0..count {
            let index = self.varint()?;
            self.varint()?;
            match next {
                Some(least) if index >= least && index <= last => next = index.checked_add(1),
                _ => return Err(Bad::Fact),
            }
        }
        Ok(self.since(start))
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
    Ok(Event::Pointed { link, count, rows, frame })
}

/// Each batch of a frame's `APPEND`s, as offsets into the whole frame, in
/// order: a loose walk of its messages by their lengths, as the frame's
/// checksum's ([`crate::frame::body_crc`]). Where the walk cannot go on, it
/// stops.
fn batch_spans(frame: &[u8], mut on: impl FnMut(u64, u64)) {
    let Some(body) = frame.get(crate::num::ix64(u64::from(FRAME_HEAD))..) else { return };
    let mut r = Reader::new(body);
    while !r.is_done() {
        let mut w = r;
        let (Ok(verb), Ok(_), Ok(len)) = (w.u8(), w.u8(), w.u32()) else { return };
        let Ok(b) = w.take(u64::from(len)) else { return };
        if verb == crate::frame::APPEND {
            let at = u64::from(FRAME_HEAD) + len64(body) - w.left() - len64(b);
            crate::raft::batches(b, |start, end| on(at + start, at + end));
        }
        r = w;
    }
}

/// Puts `frame` with each batch its `APPEND`s carry left out into `out`:
/// the bytes [`Event::Pointed`] holds. How many batches it left out.
pub fn leave_out(frame: &[u8], out: &mut Vec<u8>) -> u64 {
    let mut done = 0;
    let mut count = 0;
    batch_spans(frame, |start, end| {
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
    mut batch: impl FnMut(u64) -> Option<&'b [u8]>,
    out: &mut Vec<u8>,
) -> Result<(), Bad> {
    let bad = |_| Bad::NotOneFrame;
    let mut list = chains(rows);
    let mut r = Reader::new(frame);
    out.extend_from_slice(r.take(u64::from(FRAME_HEAD)).map_err(bad)?);
    while !r.is_done() {
        let head = r;
        let verb = r.u8().map_err(bad)?;
        r.u8().map_err(bad)?;
        let len = u64::from(r.u32().map_err(bad)?);
        out.extend_from_slice(r.since(head));
        if verb != crate::frame::APPEND {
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
        kind::RAFT => {
            let group = b.group()?;
            let fact = b.u8()?;
            if !(fact::APPENDED..=fact::READ).contains(&fact) {
                return Err(Bad::Fact);
            }
            let index = b.varint()?;
            let term = b.varint()?;
            let target = b.varint()?;
            let [has_index, has_term, has_target] = fact_numbers(fact);
            if (!has_index && index != 0)
                || (!has_term && term != 0)
                || (!has_target && target != 0)
                || target > MOST_TARGET
            {
                return Err(Bad::Fact);
            }
            let entries = b.pointer(true)?;
            let most = match fact {
                fact::APPLY => 1,
                _ if fact_has_entries(fact) => u64::MAX,
                _ => 0,
            };
            if entries.count > most {
                return Err(Bad::Fact);
            }
            let no_batch = if fact_is_tail(fact) { b.no_batch(index, entries.count)? } else { &[] };
            // An empty tail runs from nowhere: its index is 0, so it has one form.
            if fact_is_tail(fact) && entries.count == 0 && no_batch == [0] && index != 0 {
                return Err(Bad::Fact);
            }
            Event::Raft { group, fact, index, term, target, entries, no_batch }
        }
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
        kind::GO_ON => Event::GoOn,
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
