//! The link family (SHAPES 7.3): `HELLO`, once per link, and `PING`.
//!
//! **`HELLO`**
//!
//! | # | Field | Bytes |
//! |---|---|---|
//! | 1 | project | `text` |
//! | 2 | protocol version | `u8` |
//! | 3 | lowest version | `u8` |
//! | 4 | role | `u8`: 1 a member, 2 a client |
//! | 5 | member id | `id16`; zero from a client |
//! | 6 | nonce | 16 bytes, fresh for each link |
//!
//! It has no flag. A role other than 1 or 2 is refused ([`Refused::BadCode`]),
//! and a client's member id that is not zero ([`Refused::NotZero`]).
//!
//! **`PING`**: field 1, the sender's clock, a `u64` of milliseconds since
//! 1970; field 2, what the sender says of itself, rides in the message's
//! flags, with no body byte: bit 0 draining, bit 1 retiring.
//!
//! Each writer appends a whole message, its head and its length included
//! ([`crate::frame::begin_message`]); each reader takes a message's flags
//! and body as the frame's walk gave them, and must take the whole body
//! ([`Refused::Trailing`]).

use alloc::vec::Vec;

use crate::frame::{begin_message, end_message, HELLO, PING};
use crate::num::{put_u64, Reader};
use crate::text::put_text;
use crate::Refused;

/// `HELLO` field 4: who is calling.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// 1: a member of the cluster.
    Member,
    /// 2: a client.
    Client,
}

impl Role {
    /// The role's code.
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Role::Member => 1,
            Role::Client => 2,
        }
    }
}

/// A `HELLO`, read or to write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hello<'a> {
    /// Field 1.
    pub project: &'a str,
    /// Field 2.
    pub version: u8,
    /// Field 3.
    pub lowest: u8,
    /// Field 4.
    pub role: Role,
    /// Field 5: zero from a client.
    pub member: [u8; 16],
    /// Field 6.
    pub nonce: [u8; 16],
}

/// A `PING`, read or to write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ping {
    /// Field 1: milliseconds since 1970.
    pub clock: u64,
    /// Field 2, flag bit 0.
    pub draining: bool,
    /// Field 2, flag bit 1.
    pub retiring: bool,
    /// Field 2, flag bit 2: its disk is short (spec/HEAL.md 2.11).
    pub full: bool,
    /// Field 2, flag bit 3: a stopping server with no call left
    /// (spec/HEAL.md 2.7).
    pub drained: bool,
}

impl Ping {
    /// A `PING` of `clock` that says nothing of its sender.
    #[must_use]
    pub const fn at(clock: u64) -> Ping {
        Ping { clock, draining: false, retiring: false, full: false, drained: false }
    }
}

/// `PING`'s flag bit 0: the sender is draining.
pub const DRAINING: u8 = 1;
/// `PING`'s flag bit 1: the sender is retiring.
pub const RETIRING: u8 = 1 << 1;
/// `PING`'s flag bit 2: the sender's disk is short.
pub const FULL: u8 = 1 << 2;
/// `PING`'s flag bit 3: the sender is stopping and has no call left.
pub const DRAINED: u8 = 1 << 3;

/// Appends a `HELLO` message. It writes what it is given; the read is the
/// check.
///
/// # Errors
/// As [`end_message`]: a body past a `u32`'s count of bytes.
pub fn put_hello(out: &mut Vec<u8>, h: &Hello<'_>) -> Result<(), Refused> {
    let at = begin_message(out, HELLO, 0);
    put_text(out, h.project);
    out.push(h.version);
    out.push(h.lowest);
    out.push(h.role.code());
    out.extend_from_slice(&h.member);
    out.extend_from_slice(&h.nonce);
    end_message(out, at, 0)
}

/// Appends a `PING` message.
///
/// # Errors
/// None in practice: its body is 8 bytes. As [`end_message`].
pub fn put_ping(out: &mut Vec<u8>, p: Ping) -> Result<(), Refused> {
    let bit = |on: bool, b: u8| if on { b } else { 0 };
    let flags = bit(p.draining, DRAINING) | bit(p.retiring, RETIRING) | bit(p.full, FULL) | bit(p.drained, DRAINED);
    let at = begin_message(out, PING, flags);
    put_u64(out, p.clock);
    end_message(out, at, 0)
}

/// Reads a `HELLO`'s body. It has no flag: the frame's walk refused any.
///
/// # Errors
/// [`Refused::BadCode`] for a role other than 1 or 2, [`Refused::NotZero`]
/// for a client's member id that is not zero, [`Refused::Trailing`] for
/// bytes after field 6, and as the readers of each field.
pub fn hello(body: &[u8]) -> Result<Hello<'_>, Refused> {
    let mut r = Reader::new(body);
    let project = r.text()?;
    let version = r.u8()?;
    let lowest = r.u8()?;
    let role = match r.u8()? {
        1 => Role::Member,
        2 => Role::Client,
        _ => return Err(Refused::BadCode),
    };
    let member = r.take16()?;
    if role == Role::Client && member != [0; 16] {
        return Err(Refused::NotZero);
    }
    let nonce = r.take16()?;
    if !r.is_done() {
        return Err(Refused::Trailing);
    }
    Ok(Hello { project, version, lowest, role, member, nonce })
}

/// Reads a `PING`'s body and flags.
///
/// # Errors
/// [`Refused::Trailing`] for bytes after field 1, and as [`Reader::u64`].
pub fn ping(flags: u8, body: &[u8]) -> Result<Ping, Refused> {
    let mut r = Reader::new(body);
    let clock = r.u64()?;
    if !r.is_done() {
        return Err(Refused::Trailing);
    }
    Ok(Ping {
        clock,
        draining: flags & DRAINING != 0,
        retiring: flags & RETIRING != 0,
        full: flags & FULL != 0,
        drained: flags & DRAINED != 0,
    })
}
