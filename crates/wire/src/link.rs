//! The link family (SHAPES 7.3): `HELLO`, once per link, and `PING`.
//!
//! **`HELLO`**, its fields in the order of the bytes:
//!
//! | # | Field | Bytes |
//! |---|---|---|
//! | 1 | project | `text` |
//! | 2 | protocol version | `u8` |
//! | 3 | lowest version | `u8` |
//! | 4 | role | `u8`: 1 a member, 2 a client, 3 a directory link |
//! | 5 | member id | `id16` |
//! | 7 | disk id | `id16` |
//! | 6 | nonce | 16 bytes, fresh for each link |
//! | 8 | code hashes | `varint` count, then 16 bytes each |
//! | 9 | fold versions | `varint` count, then each a `varint` schedule version and a `varint` fold version, rising strictly |
//!
//! It has no flag. A role other than 1 to 3 is refused
//! ([`Refused::BadCode`]). A client's `HELLO`, and a directory's own (role
//! 3 with an empty project), name no machine: a member id or a disk id
//! that is not zero is [`Refused::NotZero`], and a code hash
//! [`Refused::BadCount`]. Only a member's names fold versions
//! ([`Refused::BadCount`]), and a pair that does not rise above the one
//! before it is [`Refused::BadList`]. Which `HELLO` a link may take, by
//! its port and its project, is the caller's.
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
pub use crate::link_heal::List;
use crate::num::{len64, put_u64, put_varint, Reader};
use crate::text::put_text;
use crate::Refused;

/// `HELLO` field 4: who is calling.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// 1: a member of the cluster.
    Member,
    /// 2: a client.
    Client,
    /// 3: a link to a directory at a `rendezvous` address, from a server or
    /// a client, and the directory's own `HELLO` on it (spec/HEAL.md 2.13).
    Directory,
}

impl Role {
    /// The role's code.
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Role::Member => 1,
            Role::Client => 2,
            Role::Directory => 3,
        }
    }

    /// The role of `code`, if it names one.
    #[must_use]
    pub const fn of(code: u8) -> Option<Role> {
        match code {
            1 => Some(Role::Member),
            2 => Some(Role::Client),
            3 => Some(Role::Directory),
            _ => None,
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
    /// Field 7: the sender's disk incarnation (SHAPES 6.2 field 6); zero
    /// from a client.
    pub disk: [u8; 16],
    /// Field 6.
    pub nonce: [u8; 16],
    /// Field 8: the code hashes this machine can run, 16 bytes each, back
    /// to back. A writer writes their count as the length over 16.
    pub hashes: &'a [u8],
    /// Field 9: the fold versions this machine's build can run
    /// ([`List::folds`]).
    pub folds: List<'a>,
}

impl<'a> Hello<'a> {
    /// A client's `HELLO` of protocol `version`, its lowest too: no member
    /// id, no disk id, no code hash and no fold version.
    #[must_use]
    pub const fn client(project: &'a str, version: u8, nonce: [u8; 16]) -> Hello<'a> {
        Hello {
            project,
            version,
            lowest: version,
            role: Role::Client,
            member: [0; 16],
            disk: [0; 16],
            nonce,
            hashes: &[],
            folds: List::NONE,
        }
    }

    /// A member's `HELLO` of protocol `version`, its lowest too: member id
    /// `member` and disk id `disk`, no code hash and no fold version.
    #[must_use]
    pub const fn member(project: &'a str, version: u8, member: [u8; 16], disk: [u8; 16], nonce: [u8; 16]) -> Hello<'a> {
        Hello { role: Role::Member, member, disk, ..Hello::client(project, version, nonce) }
    }

    /// A directory's own `HELLO` (SHAPES 7.3): role 3, no project, no ids.
    #[must_use]
    pub const fn directory(version: u8, nonce: [u8; 16]) -> Hello<'a> {
        Hello { role: Role::Directory, ..Hello::client("", version, nonce) }
    }

    /// The `HELLO` of a caller of a directory (SHAPES 7.3): role 3, its
    /// project named; a server's member id and disk id, zero from a client.
    #[must_use]
    pub const fn caller(project: &'a str, version: u8, member: [u8; 16], disk: [u8; 16], nonce: [u8; 16]) -> Hello<'a> {
        Hello { role: Role::Directory, ..Hello::member(project, version, member, disk, nonce) }
    }

    /// Its code hashes, each 16 bytes.
    pub fn hashes(&self) -> impl Iterator<Item = &[u8]> {
        self.hashes.chunks(16)
    }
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
    out.extend_from_slice(&h.disk);
    out.extend_from_slice(&h.nonce);
    put_varint(out, len64(h.hashes) / 16);
    out.extend_from_slice(h.hashes);
    put_varint(out, h.folds.count);
    out.extend_from_slice(h.folds.bytes);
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
/// [`Refused::BadCode`] for a role other than 1 to 3;
/// [`Refused::NotZero`] for a member id or a disk id, and
/// [`Refused::BadCount`] for a code hash, from a client or a directory's
/// own; [`Refused::BadCount`] for a fold version not from a member;
/// [`Refused::BadList`] for fold versions that do not rise strictly;
/// [`Refused::Trailing`] for bytes after field 9; and as the readers of
/// each field.
pub fn hello(body: &[u8]) -> Result<Hello<'_>, Refused> {
    let mut r = Reader::new(body);
    let project = r.text()?;
    let version = r.u8()?;
    let lowest = r.u8()?;
    let role = Role::of(r.u8()?).ok_or(Refused::BadCode)?;
    // A client, and a directory as it answers on its own link, name no
    // machine (SHAPES 7.3, "A directory link's `HELLO`s").
    let bare = role == Role::Client || role == Role::Directory && project.is_empty();
    let member = r.take16()?;
    let disk = r.take16()?;
    if bare && (member != [0; 16] || disk != [0; 16]) {
        return Err(Refused::NotZero);
    }
    let nonce = r.take16()?;
    let hashes = r.hashes()?;
    if bare && !hashes.is_empty() {
        return Err(Refused::BadCount);
    }
    let count = r.varint()?;
    if role != Role::Member && count != 0 {
        return Err(Refused::BadCount);
    }
    let mut last = None;
    let folds = r.list(count, |r| {
        let pair = (r.varint()?, r.varint()?);
        if last.is_some_and(|l| pair <= l) {
            return Err(Refused::BadList);
        }
        last = Some(pair);
        Ok(())
    })?;
    if !r.is_done() {
        return Err(Refused::Trailing);
    }
    Ok(Hello { project, version, lowest, role, member, disk, nonce, hashes, folds })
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
