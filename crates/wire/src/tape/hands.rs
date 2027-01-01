//! A hand-off, kind 23 (SHAPES 10.4, spec/SHELL.md 2.15): what crosses
//! from one kernel thread to another, or from `io` to a kernel thread.

use alloc::vec::Vec;

use super::event::{put_group, Group};
use super::lists::{address_list, session_list};
use super::read::Bad;
use crate::num::{len64, put_u16, put_u32, put_varint, varint_len};
use crate::text::put_text;
use crate::value::Keys;
use crate::Reader;

/// A hand-off's forms (SHAPES 10.4, kind 23; spec/SHELL.md 2.15).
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
    /// A link paused: the link thread holds a frame of it (spec/SURFACE.md
    /// 5.19 pick 4).
    pub const PAUSED: u8 = 13;
    /// A link go: the link thread holds no frame of it.
    pub const GO: u8 = 14;
    /// A holder: the address of the live server that holds a table an open
    /// waits for, from `io` (spec/DISK.md 2.10).
    pub const HOLDER: u8 = 15;
    /// Sessions known: a register applied on a `#sessions` thread, to every
    /// other thread; or the life's known sessions, from `io` right after a
    /// thread's first open (spec/SURFACE.md 5.17).
    pub const KNOWN: u8 = 24;
    /// A take made ahead is taken, from the line's hub.
    pub const TAKEN: u8 = 25;
    /// A home entry's system records, from group 0's thread to group 1's;
    /// or a group record asked of the home group, from group 1's thread
    /// to group 0's (spec/HEAL.md 2.5).
    pub const RECORDS: u8 = 26;
    /// The holder a restore reads after: the address of the live server that
    /// holds the table, from `io` (spec/DISK.md 2.13).
    pub const FOLLOWS: u8 = 27;
    /// A table followed that this server start should hold: its holder is
    /// asked for it, from `io` (spec/DISK.md 2.14).
    pub const WANTS: u8 = 28;
    /// The folder's other live servers, from `io` (spec/DISK.md 2.14).
    pub const BESIDE: u8 = 29;
}

/// One hand-off (SHAPES 10.4, kind 23): what crosses from one kernel thread
/// to another, or from `io` to a kernel thread, under `group`. A list of
/// sessions is held as its bytes, a `varint` count then each `u64`
/// ([`put_sessions`](super::put_sessions), [`sessions`](super::sessions)).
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
        /// The leader: its peer id, 0 for none (each thread numbers its own
        /// machines).
        leader: u64,
        /// The address of the other live server of this folder that holds it,
        /// `""` for none.
        holder: &'a str,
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
        /// The group's leader: its peer id, 0 for none.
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
    /// Form 10, `u8` 1, or 3 when this server founds the name: a group's
    /// open.
    Open {
        /// The resource number.
        resource: u64,
        /// The group's number, 0 or 1.
        group: u16,
        /// The resource's id.
        id: [u8; 16],
        /// Whether this server founds it: on group 0 alone, whose thread
        /// proposes the first entry (spec/HEAL.md 2.3).
        founds: bool,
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
    /// Form 13: a link paused.
    Paused {
        /// The link.
        link: u32,
    },
    /// Form 14: a link go.
    Go {
        /// The link.
        link: u32,
    },
    /// Form 15: the live server that holds the table resource number
    /// `resource`'s open waits for.
    Holder {
        /// The resource number.
        resource: u64,
        /// The holder's address.
        address: &'a str,
    },
    /// Form 25: the take the thread made ahead is taken, so its closed
    /// windows' copies may go (spec/ROWSTORE.md part 2).
    Taken,
    /// Form 24: sessions known, each a session whose lease row's register
    /// a `#sessions` thread applied and whose lapse it has not.
    Known {
        /// The sessions.
        sessions: &'a [u8],
    },
    /// Form 26: system records of a resource, a `varint` length then the
    /// records back to back as a batch holds them: the home entry at
    /// `index` applied them; at index 0, they are a group record asked of
    /// the home group.
    Records {
        /// The resource number.
        resource: u64,
        /// The home entry's index, 0 for an ask.
        index: u64,
        /// The records.
        records: &'a [u8],
    },
    /// Form 27: the restore of resource number `resource` goes on with the
    /// lines that the live server at `address` writes, which holds the table
    /// (spec/DISK.md 2.13), or, with `""`, to its end, since this one holds it
    /// (2.14).
    Follows {
        /// The resource number.
        resource: u64,
        /// The holder's address, or `""`.
        address: &'a str,
    },
    /// Form 28: this server start should hold the table of resource number
    /// `resource`, which it follows (spec/DISK.md 2.14).
    Wants {
        /// The resource number.
        resource: u64,
    },
    /// Form 29: the folder's other live servers.
    Beside {
        /// Their addresses ([`put_addresses`](super::put_addresses),
        /// [`addresses`](super::addresses)).
        addresses: &'a [u8],
    },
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
            Hand::Paused { .. } => hand::PAUSED,
            Hand::Go { .. } => hand::GO,
            Hand::Holder { .. } => hand::HOLDER,
            Hand::Follows { .. } => hand::FOLLOWS,
            Hand::Wants { .. } => hand::WANTS,
            Hand::Beside { .. } => hand::BESIDE,
            Hand::Known { .. } => hand::KNOWN,
            Hand::Taken => hand::TAKEN,
            Hand::Records { .. } => hand::RECORDS,
        }
    }

    /// The resource number the form names, if it names an open: a
    /// receiver drops a form whose number is not its group's current open
    /// (spec/SHELL.md 2.15).
    #[must_use]
    pub const fn resource(&self) -> Option<u64> {
        match self {
            Hand::Leader { resource, .. }
            | Hand::Half { resource, .. }
            | Hand::FreshHalf { resource, .. }
            | Hand::Gone { resource }
            | Hand::Wants { resource }
            | Hand::Open { resource, .. }
            | Hand::Close { resource }
            | Hand::Fresh { resource, .. }
            | Hand::Records { resource, .. } => Some(*resource),
            _ => None,
        }
    }

    /// How many bytes its body takes after the form.
    pub(super) fn len(&self) -> u64 {
        let v = |n: u64| u64::from(varint_len(n));
        let text = |t: &str| v(len64(t.as_bytes())) + len64(t.as_bytes());
        match self {
            Hand::Leader { resource, term, leader, holder, .. } => {
                v(*resource) + 18 + v(*term) + v(*leader) + text(holder)
            }
            Hand::Coming { resource, sessions } | Hand::Held { resource, sessions } => v(*resource) + len64(sessions),
            Hand::Lapses { lapsed, waiting } => len64(lapsed) + len64(waiting),
            Hand::Half { resource, len, leader, rows, .. } => {
                v(*resource) + 2 + v(*len) + 2 + 4 + v(*leader) + v(*rows)
            }
            Hand::FreshHalf { resource, point, .. } => v(*resource) + v(*point) + 1,
            Hand::Applied { resource, sessions, .. } => v(*resource) + len64(sessions) + 1,
            Hand::Gone { resource } | Hand::Wants { resource } => v(*resource),
            Hand::Dropped { sub, .. } => 4 + v(*sub),
            Hand::Open { resource, name, options, .. } => 1 + v(*resource) + 2 + 16 + text(name) + len64(options),
            Hand::Close { resource } => 1 + v(*resource),
            Hand::Fresh { resource, point } => v(*resource) + v(*point),
            Hand::Gather | Hand::Taken => 0,
            Hand::Paused { .. } | Hand::Go { .. } => 4,
            Hand::Holder { resource, address } | Hand::Follows { resource, address } => v(*resource) + text(address),
            Hand::Known { sessions: list } | Hand::Beside { addresses: list } => len64(list),
            Hand::Records { resource, index, records } => v(*resource) + v(*index) + v(len64(records)) + len64(records),
        }
    }
}

/// Appends a hand-off's form and body: kind 23's body (SHAPES 10.4). It
/// writes what it is given; the reader is the check.
pub fn put_hand(out: &mut Vec<u8>, h: &Hand<'_>) {
    out.push(h.form());
    match h {
        Hand::Leader { resource, group, term, leader, holder } => {
            put_varint(out, *resource);
            put_group(out, group);
            put_varint(out, *term);
            put_varint(out, *leader);
            put_text(out, holder);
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
        Hand::Gone { resource } | Hand::Wants { resource } => put_varint(out, *resource),
        Hand::Dropped { link, sub } => {
            put_u32(out, *link);
            put_varint(out, *sub);
        }
        Hand::Open { resource, group, id, founds, name, options } => {
            out.push(if *founds { 3 } else { 1 });
            put_varint(out, *resource);
            put_u16(out, *group);
            out.extend_from_slice(id);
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
        Hand::Gather | Hand::Taken => {}
        Hand::Paused { link } | Hand::Go { link } => put_u32(out, *link),
        Hand::Holder { resource, address } | Hand::Follows { resource, address } => {
            put_varint(out, *resource);
            put_text(out, address);
        }
        Hand::Known { sessions: list } | Hand::Beside { addresses: list } => out.extend_from_slice(list),
        Hand::Records { resource, index, records } => {
            put_varint(out, *resource);
            put_varint(out, *index);
            put_varint(out, len64(records));
            out.extend_from_slice(records);
        }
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

/// A hand-off's form and body (kind 23).
pub(super) fn hand_body<'a>(b: &mut Reader<'a>, keys: &mut Keys) -> Result<Hand<'a>, Bad> {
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
            let (term, leader) = (b.varint()?, b.varint()?);
            Hand::Leader { resource, group: Group { resource: id, group: g }, term, leader, holder: b.text()? }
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
            flag @ (1 | 3) => {
                let resource = b.varint()?;
                let g = group(b)?;
                if flag == 3 && g != 0 {
                    return Err(Bad::HandOff);
                }
                let id = b.id16()?;
                Hand::Open { resource, group: g, id, founds: flag == 3, name: b.text()?, options: b.value(keys)? }
            }
            2 => Hand::Close { resource: b.varint()? },
            _ => return Err(Bad::HandOff),
        },
        hand::FRESH => Hand::Fresh { resource: b.varint()?, point: b.varint()? },
        hand::GATHER => Hand::Gather,
        hand::PAUSED => Hand::Paused { link: b.u32()? },
        hand::GO => Hand::Go { link: b.u32()? },
        hand::HOLDER => Hand::Holder { resource: b.varint()?, address: b.text()? },
        hand::FOLLOWS => Hand::Follows { resource: b.varint()?, address: b.text()? },
        hand::WANTS => Hand::Wants { resource: b.varint()? },
        hand::BESIDE => Hand::Beside { addresses: address_list(b)? },
        hand::KNOWN => Hand::Known { sessions: session_list(b)? },
        hand::TAKEN => Hand::Taken,
        hand::RECORDS => {
            let resource = b.varint()?;
            let index = b.varint()?;
            let len = b.varint()?;
            Hand::Records { resource, index, records: b.take(len)? }
        }
        _ => return Err(Bad::HandOff),
    })
}
