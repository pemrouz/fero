//! A frame on a link (SHAPES 7.1), and the messages in it (7.2).
//!
//! | # | Field | Bytes |
//! |---|---|---|
//! | 1 | magic | `u8`: `0xF5` |
//! | 2 | protocol version | `u8`: 1 in slice 1 |
//! | 3 | reserved | `u16`: zero |
//! | 4 | body length | `u32`: the bytes of all the messages; at most the cap the reader's caller gives |
//! | 5 | header checksum | `crc`: over fields 1 to 4, then over each message's bytes in order, leaving out only the bytes of each batch an `APPEND` or a `REPAIRED` carries |
//! | 6 | messages | one or more, one after another |
//!
//! A message is its verb (`u8`), its flags (`u8`), its body's length
//! (`u32`) and its body. A flag bit its verb does not name must be zero
//! (`links.3`), so the walk refuses one ([`Refused::BadFlags`]).
//!
//! **The verbs read here** are the link messages of slice 1a: `HELLO` and
//! `PING` (7.3, [`crate::link`]), `ASK` and `ANSWER` (7.5, [`crate::ask`]),
//! and `SUB`, `SNAP`, `DELTA` and `END` (7.6, [`crate::flow`]). A verb
//! SHAPES 11.1 lists that is not built here (`DOOR` and `DIAG`, slice 7;
//! the Raft family, whose links come in slice 1b; `CREDIT`, slice 4) is
//! refused by name ([`Refused::VerbNotYet`]), and a verb it does not list
//! ends the link ([`Refused::BadVerb`]). So no batch rides a frame read
//! here, and the checksum covers every byte after field 5.
//!
//! **Writing.** [`begin`] clears the buffer and reserves the header;
//! [`begin_message`] and [`end_message`] put each message in place, its
//! length filled last; [`seal`] fills the header and its checksum. A part
//! several frames share, such as a `DELTA`'s records, which a group builds
//! once for all its subscribers, need not be copied into each: the frame is
//! written with a gap where the part goes, a [`Splice`] names the part's
//! place, length and checksum, and [`seal`] combines that checksum into the
//! frame's ([`crate::crc::combine`]). The bytes sent are the buffer with
//! each part put in its gap.
//!
//! **Reading** is strict and in place. [`head`] reads the 12 header bytes,
//! so a reader of a stream knows how many body bytes to wait for. [`read`]
//! takes one whole frame: the header, then the checksum, then the walk of
//! its messages, in that order, so a byte changed on the way is named as a
//! bad checksum, not as the fault it happens to make. Each message's body
//! is then read by its verb's reader, which must take the whole body
//! ([`Refused::Trailing`]).

use alloc::vec::Vec;

use crate::crc::{combine, crc32, update};
use crate::num::{ix, ix64, len64, put_u32, Reader};
use crate::Refused;

/// Field 1: "a fero v5 frame".
pub const MAGIC: u8 = 0xF5;
/// The protocol version slice 1 speaks (`cluster-version.1`).
pub const VERSION: u8 = 1;
/// The header's bytes: fields 1 to 5.
pub const HEAD: u32 = 12;
/// A message's head: its verb, flags and length.
pub const MESSAGE_HEAD: u32 = 6;
/// The cap slice 1 gives a reader: 2^22 bytes of body, section 1's 4 MB,
/// the largest frame there is (a catch-up frame).
pub const CAP: u32 = 1 << 22;

/// `HELLO` (7.3).
pub const HELLO: u8 = 0x01;
/// `DOOR` (7.3), slice 7.
pub const DOOR: u8 = 0x02;
/// `PING` (7.3).
pub const PING: u8 = 0x03;
/// `DIAG` (7.3), slice 7.
pub const DIAG: u8 = 0x04;
/// `VOTE`, the first of the Raft family (7.4), `0x10` to `0x18`.
pub const VOTE: u8 = 0x10;
/// `REPAIRED`, the last of the Raft family (7.4).
pub const REPAIRED: u8 = 0x18;
/// `ASK` (7.5).
pub const ASK: u8 = 0x20;
/// `ANSWER` (7.5).
pub const ANSWER: u8 = 0x21;
/// `SUB` (7.6).
pub const SUB: u8 = 0x30;
/// `SNAP` (7.6).
pub const SNAP: u8 = 0x31;
/// `DELTA` (7.6).
pub const DELTA: u8 = 0x32;
/// `END` (7.6).
pub const END: u8 = 0x33;
/// `CREDIT` (7.6), slice 4.
pub const CREDIT: u8 = 0x34;

/// The flag bits `verb` names, for a verb read here: `PING`'s state (bit 0
/// draining, bit 1 retiring), `ASK`'s resource check (bit 0; bit 1 is kept
/// for slice 7's trace context, so it is not named yet), `ANSWER`'s four,
/// and `SNAP`'s part (bit 0 first, bit 1 last, bit 2 cut, bit 3 piece).
/// `HELLO`, `SUB`, `DELTA` and `END` name none.
///
/// # Errors
/// [`Refused::VerbNotYet`] for a verb SHAPES 11.1 lists that is not read
/// here, and [`Refused::BadVerb`] for one it does not list.
pub const fn flags_named(verb: u8) -> Result<u8, Refused> {
    match verb {
        HELLO | SUB | DELTA | END => Ok(0),
        PING => Ok(0b11),
        SNAP => Ok(0b1111),
        ASK => Ok(0b1),
        ANSWER => Ok(0b1111),
        DOOR | DIAG | VOTE..=REPAIRED | CREDIT => Err(Refused::VerbNotYet),
        _ => Err(Refused::BadVerb),
    }
}

/// Clears `out` and reserves a frame's header, which [`seal`] fills.
pub fn begin(out: &mut Vec<u8>) {
    out.clear();
    out.resize(ix(HEAD), 0);
}

/// Appends a message's head, verb `verb` and flags `flags`, with its length
/// left to [`end_message`]; gives the place it starts. It writes what it is
/// given; the reader is the check.
pub fn begin_message(out: &mut Vec<u8>, verb: u8, flags: u8) -> u64 {
    let at = len64(out);
    out.push(verb);
    out.push(flags);
    put_u32(out, 0);
    at
}

/// Fills the length of the message begun at `at`: the bytes after its head
/// in `out`, and `shared` more, the bytes of the parts spliced into it.
///
/// # Errors
/// [`Refused::BadLength`] when no message head is at `at`, or the body
/// passes a `u32`'s count of bytes.
pub fn end_message(out: &mut [u8], at: u64, shared: u64) -> Result<(), Refused> {
    let body = len64(out)
        .checked_sub(at)
        .and_then(|n| n.checked_sub(u64::from(MESSAGE_HEAD)))
        .and_then(|n| n.checked_add(shared))
        .and_then(|n| u32::try_from(n).ok())
        .ok_or(Refused::BadLength)?;
    let field = out.get_mut(ix64(at + 2)..ix64(at + 6)).ok_or(Refused::BadLength)?;
    field.copy_from_slice(&body.to_le_bytes());
    Ok(())
}

/// A part spliced into a frame: it goes at byte `at` of the frame's buffer
/// (counted from the frame's first byte, so at least [`HEAD`]), holds `len`
/// bytes, and has the checksum `crc` ([`crate::crc::crc32`] of its bytes).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Splice {
    /// Where the part goes in the frame's buffer.
    pub at: u64,
    /// Its length in bytes.
    pub len: u32,
    /// The CRC of its bytes.
    pub crc: u32,
}

/// Seals the frame in `out`, begun by [`begin`]: fills the header with
/// protocol version `version`, the body's length (the buffer's bytes after
/// the header, plus each spliced part's) and the checksum over fields 1 to
/// 4 and then the body, each part's checksum combined in at its place.
/// `parts` are in the order they go, none before the header or past the
/// buffer's end; two may go at one place, in the order given.
///
/// # Errors
/// [`Refused::BadLength`] for a buffer shorter than the header, a body past
/// a `u32`'s count of bytes, or parts out of order or out of the buffer.
pub fn seal(out: &mut [u8], version: u8, parts: &[Splice]) -> Result<(), Refused> {
    let end = len64(out);
    let mut body = end.checked_sub(u64::from(HEAD)).ok_or(Refused::BadLength)?;
    let mut last = u64::from(HEAD);
    for p in parts {
        if p.at < last || p.at > end {
            return Err(Refused::BadLength);
        }
        last = p.at;
        body += u64::from(p.len);
    }
    let body = u32::try_from(body).map_err(|_| Refused::BadLength)?;
    let fields = [MAGIC, version, 0, 0].into_iter().chain(body.to_le_bytes());
    for (b, field) in out.iter_mut().zip(fields) {
        *b = field;
    }
    let mut crc = crc32(&out[..8]);
    let mut from = u64::from(HEAD);
    for p in parts {
        crc = update(crc, &out[ix64(from)..ix64(p.at)]);
        crc = combine(crc, p.crc, u64::from(p.len));
        from = p.at;
    }
    crc = update(crc, &out[ix64(from)..]);
    out[8..12].copy_from_slice(&crc.to_le_bytes());
    Ok(())
}

/// A frame's header, read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Head {
    /// Field 2: the sender's protocol version.
    pub version: u8,
    /// Field 4: the bytes of the messages.
    pub len: u32,
    /// Field 5: the checksum.
    pub crc: u32,
}

/// Reads a frame's header from the start of `bytes`, under a cap of `cap`
/// body bytes, so a reader of a stream knows how many to wait for.
///
/// # Errors
/// [`Refused::PastEnd`] for fewer than 12 bytes; [`Refused::BadMagic`],
/// [`Refused::NotZero`] for the reserved field, [`Refused::BadLength`] for a
/// body of no byte, which holds no message, and [`Refused::TooBig`] for one
/// past `cap`.
pub fn head(bytes: &[u8], cap: u32) -> Result<Head, Refused> {
    let mut r = Reader::new(bytes);
    if r.u8()? != MAGIC {
        return Err(Refused::BadMagic);
    }
    let version = r.u8()?;
    if r.u16()? != 0 {
        return Err(Refused::NotZero);
    }
    let len = r.u32()?;
    let crc = r.u32()?;
    if len == 0 {
        return Err(Refused::BadLength);
    }
    if len > cap {
        return Err(Refused::TooBig);
    }
    Ok(Head { version, len, crc })
}

/// One message of a frame, its body as a slice of the frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Message<'a> {
    /// Field 1: the verb, one read here.
    pub verb: u8,
    /// Field 2: the flags, only bits the verb names.
    pub flags: u8,
    /// Field 4: the body, its length field 3's.
    pub body: &'a [u8],
}

/// A frame read: its header and its messages, each walked and checked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frame<'a> {
    /// The header.
    pub head: Head,
    /// The messages' bytes, field 6.
    pub body: &'a [u8],
}

impl<'a> Frame<'a> {
    /// The messages, in order. The read walked them all, so this walk
    /// meets no fault.
    #[must_use]
    pub const fn messages(&self) -> Messages<'a> {
        Messages { r: Reader::new(self.body) }
    }
}

/// The messages of a frame read, in order.
#[derive(Clone, Copy, Debug)]
pub struct Messages<'a> {
    r: Reader<'a>,
}

impl<'a> Iterator for Messages<'a> {
    type Item = Message<'a>;

    fn next(&mut self) -> Option<Message<'a>> {
        self.r.message().ok()
    }
}

impl<'a> Reader<'a> {
    /// One message (SHAPES 7.2): its verb, which must be one read here, its
    /// flags, which must name only bits the verb names, then its length and
    /// its body.
    ///
    /// # Errors
    /// As [`flags_named`] for the verb; [`Refused::BadFlags`] for a flag bit
    /// the verb does not name; [`Refused::PastEnd`] for a body past the end.
    pub fn message(&mut self) -> Result<Message<'a>, Refused> {
        let mut r = *self;
        let verb = r.u8()?;
        let named = flags_named(verb)?;
        let flags = r.u8()?;
        if flags & !named != 0 {
            return Err(Refused::BadFlags);
        }
        let len = r.u32()?;
        let body = r.take(u64::from(len))?;
        *self = r;
        Ok(Message { verb, flags, body })
    }
}

/// Reads one whole frame, `bytes` holding it and nothing more, under a cap
/// of `cap` body bytes: the header ([`head`]), then the checksum, then the
/// walk of every message ([`Reader::message`]).
///
/// # Errors
/// As [`head`]; [`Refused::PastEnd`] for bytes that end before the body
/// does, and [`Refused::Trailing`] for bytes after it;
/// [`Refused::BadCrc`] for a checksum that is not the CRC of fields 1 to 4
/// and the body; as [`Reader::message`] for each message, and
/// [`Refused::PastEnd`] for one that runs past the body.
pub fn read(bytes: &[u8], cap: u32) -> Result<Frame<'_>, Refused> {
    let h = head(bytes, cap)?;
    let mut r = Reader::new(bytes);
    let fields = r.take(8)?;
    r.take(4)?;
    let body = r.take(u64::from(h.len))?;
    if !r.is_done() {
        return Err(Refused::Trailing);
    }
    if update(crc32(fields), body) != h.crc {
        return Err(Refused::BadCrc);
    }
    let mut walk = Reader::new(body);
    while !walk.is_done() {
        walk.message()?;
    }
    Ok(Frame { head: h, body })
}
