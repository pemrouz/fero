//! A frame read into its parts: what a server's link thread hands the
//! kernel with the frame (`links.8`; spec/SHELL.md 2.7).
//!
//! [`read`] takes one whole frame from a peer and reads it strictly: the
//! frame (its header under the cap its caller gives, its checksum, the walk
//! of its messages), its protocol version, then every message by its
//! verb's reader, each in its one legal form. It gives each message's verb,
//! flags and where its legal body lies, and for an `ASK` its kind and its
//! stream. It is pure: a replay that calls it on the frame's bytes gets the
//! same parts the link thread got.
//!
//! **What a server takes.** From any peer: `PING`, `ASK` (7.5), `SUB` and
//! `END` (7.6). From a client alone: `CREDIT` (7.6). From a member alone: `ANSWER`, to an ask it relayed, the
//! five Raft verbs and `QUIET` (7.4; spec/HEAL.md 2.9). From a directory
//! (role 3, a link this server dialled to its `rendezvous`): `PING` and
//! `LISTING` alone (7.3; spec/HEAL.md 2.13). Never: a second `HELLO`, `SNAP` or `DELTA`,
//! which only a server sends, nor `ANNOUNCE`, `WITHDRAW` or `LOOKUP`,
//! which only a directory takes; each is refused [`Refused::BadVerb`], as
//! a member-only verb from a client is, and a `CREDIT` from a member.
//!
//! **What the caller gives** ([`Limits`]), as [`crate::frame::read`] takes
//! its cap: the version the frame must carry; the frame's cap; the cap on
//! each batch an `APPEND` carries, read from the batch's own length; the
//! bound on every Raft term and index (`links.7`, [`crate::raft::MOST`]);
//! and whether an `ASK` that has one meaning in a form that is not the
//! legal one (a long `varint`, a float that holds an `i32`, a NaN in other
//! bits) is written again in its legal form (`links.5`), into the parts'
//! own buffer, and read there. This crate makes no decision: the caller's
//! rule markers give each.
//!
//! **What it leaves to the caller.** A batch's checksum and records, read
//! once by the receiver (`batch-checksum.1`); and whatever needs the link's
//! state: a call's number rising on its link, a Raft verb naming its link's
//! member and the receiver.

use alloc::vec::Vec;

use crate::ask::{ask, AskKind};
use crate::frame::{self, ANSWER, ASK, CREDIT, END, HEAD, LISTING, MESSAGE_HEAD, PING, QUIET, SUB, TRANSFER};
use crate::link::Role;
use crate::num::{ix, len64, Reader};
use crate::raft;
use crate::raft_heal;
use crate::{Keys, Refused};

/// What the caller of [`read`] gives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// The protocol version every frame must carry (SHAPES 7.1 field 2).
    pub version: u8,
    /// The cap on a frame's body, in bytes (`links.4`).
    pub frame: u32,
    /// The cap on each batch an `APPEND` carries, in bytes (`links.4`).
    pub batch: u64,
    /// The bound on every Raft term and index (`links.7`).
    pub bound: u64,
    /// Whether an ask with one meaning in a form that is not the legal one
    /// is written again in its legal form (`links.5`).
    pub again: bool,
}

/// Where a message's legal body lies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Body {
    /// Bytes `at` to `at + len` of the frame, as it came.
    Frame {
        /// Its first byte, counted from the frame's first.
        at: u64,
        /// Its length.
        len: u64,
    },
    /// Bytes `at` to `at + len` of [`Parts::again`]: an `ASK` written
    /// again in its legal form.
    Again {
        /// Its first byte in the buffer.
        at: u64,
        /// Its length.
        len: u64,
    },
}

/// One message of a frame read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Part {
    /// Its verb.
    pub verb: u8,
    /// Its flags.
    pub flags: u8,
    /// Where its legal body lies.
    pub body: Body,
    /// For an `ASK`: its kind and its stream (fields 2 and 5); none for
    /// one of kind 6, a system record (SHAPES 7.5).
    pub ask: Option<(AskKind, u64)>,
    /// For an `ASK`: its ask number (field 1), which a call's link must
    /// see rise; 0 for any other verb.
    pub number: u64,
}

/// A frame's parts: each message in the frame's order, and the legal
/// bodies of the asks written again.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Parts {
    /// Each message, in order.
    pub messages: Vec<Part>,
    /// The asks written again, one after another.
    pub again: Vec<u8>,
}

impl Parts {
    /// Empties both lists and keeps their room.
    pub fn clear(&mut self) {
        self.messages.clear();
        self.again.clear();
    }

    /// The legal body of `part`, from `frame`, the bytes it was read from.
    #[must_use]
    pub fn body<'a>(&'a self, frame: &'a [u8], part: &Part) -> &'a [u8] {
        let (from, at, len) = match part.body {
            Body::Frame { at, len } => (frame, at, len),
            Body::Again { at, len } => (&self.again[..], at, len),
        };
        let mut r = Reader::new(from);
        if r.take(at).is_err() {
            return &[];
        }
        r.take(len).unwrap_or(&[])
    }
}

/// Reads the messages behind the header of `part`, the part of a frame a
/// tape holds (SHAPES 10.4, kind 25), into `out`, as [`read`] reads a
/// frame's. The header is not checked: it is the whole frame's, whose other
/// messages are not there, and the frame read before its part was cut.
///
/// # Errors
/// As [`read`], but for the header's.
pub fn read_part(
    part: &[u8],
    role: Role,
    limits: &Limits,
    keys: &mut Keys,
    room: &mut Vec<u8>,
    out: &mut Parts,
) -> Result<(), Refused> {
    out.clear();
    messages(part.get(ix(HEAD)..).ok_or(Refused::PastEnd)?, role, limits, keys, room, out)
}

/// Reads `bytes`, one whole frame from a peer of kind `role`, into `out`,
/// which it clears first; `keys` is the room the strict reads keep a wide
/// object's keys in, and `room` the one an ask written again goes through.
///
/// # Errors
/// As [`crate::frame::read`] under `limits.frame`; [`Refused::BadCode`] for
/// a frame of another version; [`Refused::BadVerb`] for a verb a server
/// never takes from a peer of this kind; as each verb's reader, an `ASK`'s
/// written again when `limits.again` and its sent form has one meaning; and
/// [`Refused::TooBig`] for a batch an `APPEND` carries past `limits.batch`.
/// On a refusal `out` holds the parts read before it; they mean nothing.
pub fn read(
    bytes: &[u8],
    role: Role,
    limits: &Limits,
    keys: &mut Keys,
    room: &mut Vec<u8>,
    out: &mut Parts,
) -> Result<(), Refused> {
    out.clear();
    let f = frame::read(bytes, limits.frame)?;
    if f.head.version != limits.version {
        return Err(Refused::BadCode);
    }
    messages(f.body, role, limits, keys, room, out)
}

/// The messages of a frame, `body` the bytes behind its header, each read
/// by its verb's reader into `out`.
fn messages(
    body: &[u8],
    role: Role,
    limits: &Limits,
    keys: &mut Keys,
    room: &mut Vec<u8>,
    out: &mut Parts,
) -> Result<(), Refused> {
    let member = role == Role::Member;
    let directory = role == Role::Directory;
    let size = len64(body);
    let mut r = Reader::new(body);
    while !r.is_done() {
        // The body's first byte: the frame's header, the messages before
        // and this message's head.
        let at = u64::from(HEAD) + (size - r.left()) + u64::from(MESSAGE_HEAD);
        let m = r.message()?;
        let len = len64(m.body);
        let mut body = Body::Frame { at, len };
        let mut kind = None;
        let mut number = 0;
        match m.verb {
            PING => {
                crate::link::ping(m.flags, m.body)?;
            }
            LISTING if directory => {
                crate::link_heal::read(LISTING, m.flags, m.body)?;
            }
            _ if directory => return Err(Refused::BadVerb),
            ASK if crate::system::is_system_ask(m.body) => {
                // A client asks for a resource's drop so, and for nothing
                // else; a member for a group's record or a drop's step.
                let a = crate::system::system_ask(m.flags, m.body)?;
                if !member && a.body != crate::system::Body::Drop(crate::system::DropStep::Closed) {
                    return Err(Refused::BadCode);
                }
                number = a.ask;
            }
            ASK => {
                let (k, n, b) = take_ask(m.flags, m.body, limits, keys, room, out)?;
                kind = Some(k);
                number = n;
                if let Some(b) = b {
                    body = b;
                }
            }
            SUB => {
                crate::flow::sub(m.flags, m.body)?;
            }
            END => {
                crate::flow::end(m.flags, m.body)?;
            }
            CREDIT if role == Role::Client => {
                crate::flow::sub_credit(m.body)?;
            }
            ANSWER if member => {
                crate::answer::answer(m.flags, m.body, keys)?;
            }
            v @ (QUIET | TRANSFER) if member => {
                raft_heal::read(v, m.flags, m.body, limits.bound)?;
            }
            v if member && raft::is_raft(v) => {
                raft::read_within(v, m.flags, m.body, limits.bound, limits.batch)?;
            }
            _ => return Err(Refused::BadVerb),
        }
        out.messages.push(Part { verb: m.verb, flags: m.flags, body, ask: kind, number });
    }
    Ok(())
}

/// What an `ASK`'s read gives: its kind and stream, its number, and where
/// its legal body went if not in the frame.
type AskRead = ((AskKind, u64), u64, Option<Body>);

/// An `ASK`'s body read strictly, or written again in its legal form and
/// read there.
fn take_ask(
    flags: u8,
    body: &[u8],
    limits: &Limits,
    keys: &mut Keys,
    room: &mut Vec<u8>,
    out: &mut Parts,
) -> Result<AskRead, Refused> {
    match ask(flags, body, keys) {
        Ok(a) => Ok(((a.kind, a.stream), a.ask, None)),
        Err(Refused::LongVarint | Refused::IntAsFloat | Refused::OtherNan) if limits.again => {
            crate::again::ask(flags, body, room)?;
            let a = ask(flags, room, keys)?;
            let kind = (a.kind, a.stream);
            let number = a.ask;
            let at = len64(&out.again);
            out.again.extend_from_slice(room);
            Ok((kind, number, Some(Body::Again { at, len: len64(room) })))
        }
        Err(e) => Err(e),
    }
}
