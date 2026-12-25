//! Slice 2's link verbs (SHAPES 7.3; spec/HEAL.md 3.2): the soft
//! directory's four, `ANNOUNCE`, `WITHDRAW`, `LOOKUP` and `LISTING`
//! (`soft-directory`), and `HINT`, a planner hint between servers
//! (`planner-hints`).
//!
//! The frame's walk ([`crate::frame::flags_named`]) takes the directory's
//! four and still refuses `HINT`'s code; this module reads one message's
//! verb, flags and body, as [`crate::raft::read`] does, and
//! [`crate::parts::read`] takes a `LISTING` from a directory alone. A directory link's `HELLO` (role 3) is
//! [`crate::link`]'s, with every `HELLO`.
//!
//! **One legal form.** Every flag is zero ([`Refused::BadFlags`]). A kind
//! byte is one the verb names ([`Refused::BadCode`]). A `HINT` names one
//! group or more, rising strictly ([`Refused::BadCount`] for none,
//! [`Refused::BadList`] for an order that does not rise), and one machine
//! for gone and lead, one or more for place ([`Refused::BadCount`]); its
//! machines are in placement order, so they need not rise, but no machine
//! is named twice ([`Refused::BadList`]), as in a placement record
//! (SHAPES 8). Each text is a
//! `text` (UTF-8, its length in its shortest form). The whole body is read
//! ([`Refused::Trailing`]).

use alloc::vec::Vec;

use crate::frame::{begin_message, end_message, ANNOUNCE, HINT, LISTING, LOOKUP, WITHDRAW};
use crate::num::{len64, put_u16, put_u64, put_varint};
use crate::system::twice;
use crate::text::put_text;
use crate::{Reader, Refused};

/// The kinds of `ANNOUNCE`, `WITHDRAW`, `LOOKUP` and `LISTING`: 1 a
/// resource, 2 a machine.
pub mod kind {
    /// A resource: its name, and for `ANNOUNCE` its id and address.
    pub const RESOURCE: u8 = 1;
    /// A machine: the sender, or the machines a directory knows.
    pub const MACHINE: u8 = 2;
}

/// A `HINT`'s kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HintKind {
    /// 1: a machine is gone.
    Gone,
    /// 2: a machine should lead.
    Lead,
    /// 3: a placement, in order.
    Place,
}

impl HintKind {
    /// Its code.
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            HintKind::Gone => 1,
            HintKind::Lead => 2,
            HintKind::Place => 3,
        }
    }

    /// The kind of `code`, if it names one.
    #[must_use]
    pub const fn of(code: u8) -> Option<HintKind> {
        match code {
            1 => Some(HintKind::Gone),
            2 => Some(HintKind::Lead),
            3 => Some(HintKind::Place),
            _ => None,
        }
    }
}

/// A machine, as `ANNOUNCE`'s kind 2 and `LISTING`'s kind 2 hold it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Machine<'a> {
    /// Its peer id.
    pub peer: u64,
    /// Its member address.
    pub address: &'a str,
    /// The copies it holds.
    pub copies: u64,
    /// Its room: the share of its disk free, in 256ths.
    pub room: u8,
    /// Its code hashes, 16 bytes each, back to back (`HELLO` field 8). A
    /// writer writes their count as the length over 16.
    pub hashes: &'a [u8],
}

impl Machine<'_> {
    /// Its code hashes, each 16 bytes.
    pub fn hashes(&self) -> impl Iterator<Item = &[u8]> {
        self.hashes.chunks(16)
    }
}

/// A list read in place, its items checked as it was read: a count and the
/// bytes that hold them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct List<'a> {
    pub(crate) count: u64,
    pub(crate) bytes: &'a [u8],
}

impl<'a> List<'a> {
    /// A list of no item.
    pub const NONE: List<'static> = List { count: 0, bytes: &[] };

    /// How many items it holds.
    #[must_use]
    pub const fn count(&self) -> u64 {
        self.count
    }

    /// Its items as texts, for a listing of addresses.
    pub fn texts(&self) -> impl Iterator<Item = &'a str> {
        let mut r = Reader::new(self.bytes);
        core::iter::from_fn(move || r.text().ok())
    }

    /// Its items as machines, for a listing of machines.
    pub fn machines(&self) -> impl Iterator<Item = Machine<'a>> {
        let mut r = Reader::new(self.bytes);
        core::iter::from_fn(move || r.machine().ok())
    }

    /// Its items as group numbers, for a hint's groups.
    pub fn groups(&self) -> impl Iterator<Item = u16> + 'a {
        let mut r = Reader::new(self.bytes);
        core::iter::from_fn(move || r.u16().ok())
    }

    /// Its items as peer ids, for a hint's machines.
    pub fn peers(&self) -> impl Iterator<Item = u64> + 'a {
        let mut r = Reader::new(self.bytes);
        core::iter::from_fn(move || r.u64().ok())
    }

    /// Its items as fold versions, for a `HELLO`'s field 9: each `data`'s
    /// schedule version, then fero's fold version.
    pub fn folds(&self) -> impl Iterator<Item = (u64, u64)> + 'a {
        let mut r = Reader::new(self.bytes);
        core::iter::from_fn(move || Some((r.varint().ok()?, r.varint().ok()?)))
    }
}

/// A `HINT`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hint<'a> {
    /// Field 1.
    pub kind: HintKind,
    /// Field 2: whose groups.
    pub resource: [u8; 16],
    /// Field 3: the groups, one or more, rising.
    pub groups: List<'a>,
    /// Field 4: the machines' peer ids, in placement order, none twice.
    pub machines: List<'a>,
}

/// One of slice 2's link messages, read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Link<'a> {
    /// `ANNOUNCE` kind 1: a resource held, its id and the address to dial.
    AnnounceResource {
        /// Its name.
        name: &'a str,
        /// Its id.
        id: [u8; 16],
        /// The address to dial for it.
        address: &'a str,
    },
    /// `ANNOUNCE` kind 2: the sender as a machine.
    AnnounceMachine(Machine<'a>),
    /// `WITHDRAW` kind 1: a resource no longer held, by name.
    WithdrawResource(&'a str),
    /// `WITHDRAW` kind 2: the machine itself.
    WithdrawMachine,
    /// `LOOKUP` kind 1: a resource, by name.
    LookupResource {
        /// The asker's lookup number.
        number: u64,
        /// The name.
        name: &'a str,
    },
    /// `LOOKUP` kind 2: the machines.
    LookupMachines {
        /// The asker's lookup number.
        number: u64,
    },
    /// `LISTING` kind 1: the addresses found, as texts.
    ListingAddresses {
        /// The lookup number it answers.
        number: u64,
        /// The addresses; none is "none found".
        addresses: List<'a>,
    },
    /// `LISTING` kind 2: the machines found.
    ListingMachines {
        /// The lookup number it answers.
        number: u64,
        /// The machines; none is "none found".
        machines: List<'a>,
    },
    /// `HINT`.
    Hint(Hint<'a>),
}

/// Whether `verb` is one of the five this module reads.
#[must_use]
pub const fn is_heal(verb: u8) -> bool {
    matches!(verb, ANNOUNCE | WITHDRAW | LOOKUP | LISTING | HINT)
}

fn put_machine_body(out: &mut Vec<u8>, m: &Machine<'_>) {
    put_u64(out, m.peer);
    put_text(out, m.address);
    put_varint(out, m.copies);
    out.push(m.room);
    put_varint(out, len64(m.hashes) / 16);
    out.extend_from_slice(m.hashes);
}

/// Appends one of slice 2's link messages, whole. A list read in place is
/// written back as it was read; [`put_listing_addresses`],
/// [`put_listing_machines`] and [`put_hint`] write one from its items.
///
/// # Errors
/// As [`end_message`]: a body past a `u32`'s count of bytes.
pub fn put(out: &mut Vec<u8>, m: &Link<'_>) -> Result<(), Refused> {
    let verb = match m {
        Link::AnnounceResource { .. } | Link::AnnounceMachine(_) => ANNOUNCE,
        Link::WithdrawResource(_) | Link::WithdrawMachine => WITHDRAW,
        Link::LookupResource { .. } | Link::LookupMachines { .. } => LOOKUP,
        Link::ListingAddresses { .. } | Link::ListingMachines { .. } => LISTING,
        Link::Hint(_) => HINT,
    };
    let at = begin_message(out, verb, 0);
    match *m {
        Link::AnnounceResource { name, id, address } => {
            out.push(kind::RESOURCE);
            put_text(out, name);
            out.extend_from_slice(&id);
            put_text(out, address);
        }
        Link::AnnounceMachine(ref machine) => {
            out.push(kind::MACHINE);
            put_machine_body(out, machine);
        }
        Link::WithdrawResource(name) => {
            out.push(kind::RESOURCE);
            put_text(out, name);
        }
        Link::WithdrawMachine => out.push(kind::MACHINE),
        Link::LookupResource { number, name } => {
            put_varint(out, number);
            out.push(kind::RESOURCE);
            put_text(out, name);
        }
        Link::LookupMachines { number } => {
            put_varint(out, number);
            out.push(kind::MACHINE);
        }
        Link::ListingAddresses { number, addresses: list } | Link::ListingMachines { number, machines: list } => {
            put_varint(out, number);
            out.push(if matches!(m, Link::ListingAddresses { .. }) { kind::RESOURCE } else { kind::MACHINE });
            put_varint(out, list.count);
            out.extend_from_slice(list.bytes);
        }
        Link::Hint(h) => {
            out.push(h.kind.code());
            out.extend_from_slice(&h.resource);
            put_varint(out, h.groups.count);
            out.extend_from_slice(h.groups.bytes);
            put_varint(out, h.machines.count);
            out.extend_from_slice(h.machines.bytes);
        }
    }
    end_message(out, at, 0)
}

/// Appends a `LISTING` of kind 1: the addresses found for lookup `number`.
///
/// # Errors
/// As [`end_message`].
pub fn put_listing_addresses(out: &mut Vec<u8>, number: u64, addresses: &[&str]) -> Result<(), Refused> {
    let at = begin_message(out, LISTING, 0);
    put_varint(out, number);
    out.push(kind::RESOURCE);
    put_varint(out, len64(addresses));
    for a in addresses {
        put_text(out, a);
    }
    end_message(out, at, 0)
}

/// Appends a `LISTING` of kind 2: the machines found for lookup `number`.
///
/// # Errors
/// As [`end_message`].
pub fn put_listing_machines(out: &mut Vec<u8>, number: u64, machines: &[Machine<'_>]) -> Result<(), Refused> {
    let at = begin_message(out, LISTING, 0);
    put_varint(out, number);
    out.push(kind::MACHINE);
    put_varint(out, len64(machines));
    for m in machines {
        put_machine_body(out, m);
    }
    end_message(out, at, 0)
}

/// Appends a `HINT`.
///
/// # Errors
/// As [`end_message`].
pub fn put_hint(
    out: &mut Vec<u8>,
    kind: HintKind,
    resource: &[u8; 16],
    groups: &[u16],
    machines: &[u64],
) -> Result<(), Refused> {
    let at = begin_message(out, HINT, 0);
    out.push(kind.code());
    out.extend_from_slice(resource);
    put_varint(out, len64(groups));
    for &g in groups {
        put_u16(out, g);
    }
    put_varint(out, len64(machines));
    for &p in machines {
        put_u64(out, p);
    }
    end_message(out, at, 0)
}

impl<'a> Reader<'a> {
    /// A machine as `ANNOUNCE`'s kind 2 holds it.
    fn machine(&mut self) -> Result<Machine<'a>, Refused> {
        let mut r = *self;
        let peer = r.u64()?;
        let address = r.text()?;
        let copies = r.varint()?;
        let room = r.u8()?;
        let hashes = r.hashes()?;
        *self = r;
        Ok(Machine { peer, address, copies, room, hashes })
    }

    /// Code hashes as `HELLO` field 8 holds them: a `varint` count, then 16
    /// bytes each, given back to back.
    pub(crate) fn hashes(&mut self) -> Result<&'a [u8], Refused> {
        let mut r = *self;
        let count = r.varint()?;
        let hashes = r.take(count.checked_mul(16).ok_or(Refused::PastEnd)?)?;
        *self = r;
        Ok(hashes)
    }

    /// A list of `count` items, each read by `item`.
    pub(crate) fn list(
        &mut self,
        count: u64,
        mut item: impl FnMut(&mut Reader<'a>) -> Result<(), Refused>,
    ) -> Result<List<'a>, Refused> {
        let mut r = *self;
        let from = r;
        for _ in 0..count {
            item(&mut r)?;
        }
        let bytes = r.since(from);
        *self = r;
        Ok(List { count, bytes })
    }
}

/// A `HINT`'s fields.
fn hint<'a>(r: &mut Reader<'a>) -> Result<Hint<'a>, Refused> {
    let kind = HintKind::of(r.u8()?).ok_or(Refused::BadCode)?;
    let resource = r.take16()?;
    let count = r.varint()?;
    if count == 0 {
        return Err(Refused::BadCount);
    }
    let mut last = None;
    let groups = r.list(count, |r| {
        let g = r.u16()?;
        if last.is_some_and(|l| g <= l) {
            return Err(Refused::BadList);
        }
        last = Some(g);
        Ok(())
    })?;
    let count = r.varint()?;
    if count == 0 || count != 1 && kind != HintKind::Place {
        return Err(Refused::BadCount);
    }
    let machines = r.list(count, |r| r.u64().map(|_| ()))?;
    if twice(machines.count, machines.bytes) {
        return Err(Refused::BadList);
    }
    Ok(Hint { kind, resource, groups, machines })
}

/// Reads one of slice 2's link messages' bodies, its verb and flags as the
/// message's head gave them.
///
/// # Errors
/// [`Refused::BadVerb`] for a verb that is not one of the five;
/// [`Refused::BadFlags`] for any flag; [`Refused::BadCode`] for a kind the
/// verb does not name; [`Refused::BadCount`] and [`Refused::BadList`] for a
/// `HINT`'s groups and machines as the module says; [`Refused::Trailing`]
/// for bytes after the last field; and as the readers of each field.
pub fn read(verb: u8, flags: u8, body: &[u8]) -> Result<Link<'_>, Refused> {
    if !is_heal(verb) {
        return Err(Refused::BadVerb);
    }
    if flags != 0 {
        return Err(Refused::BadFlags);
    }
    let mut r = Reader::new(body);
    let read = match verb {
        ANNOUNCE => match r.u8()? {
            kind::RESOURCE => Link::AnnounceResource { name: r.text()?, id: r.take16()?, address: r.text()? },
            kind::MACHINE => Link::AnnounceMachine(r.machine()?),
            _ => return Err(Refused::BadCode),
        },
        WITHDRAW => match r.u8()? {
            kind::RESOURCE => Link::WithdrawResource(r.text()?),
            kind::MACHINE => Link::WithdrawMachine,
            _ => return Err(Refused::BadCode),
        },
        LOOKUP => {
            let number = r.varint()?;
            match r.u8()? {
                kind::RESOURCE => Link::LookupResource { number, name: r.text()? },
                kind::MACHINE => Link::LookupMachines { number },
                _ => return Err(Refused::BadCode),
            }
        }
        LISTING => {
            let number = r.varint()?;
            let kind = r.u8()?;
            if kind != kind::RESOURCE && kind != kind::MACHINE {
                return Err(Refused::BadCode);
            }
            let count = r.varint()?;
            match kind {
                kind::RESOURCE => {
                    Link::ListingAddresses { number, addresses: r.list(count, |r| r.text().map(|_| ()))? }
                }
                kind::MACHINE => {
                    Link::ListingMachines { number, machines: r.list(count, |r| r.machine().map(|_| ()))? }
                }
                _ => return Err(Refused::BadCode),
            }
        }
        _ => Link::Hint(hint(&mut r)?),
    };
    if !r.is_done() {
        return Err(Refused::Trailing);
    }
    Ok(read)
}
