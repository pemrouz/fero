//! A hand-in (SHAPES 10.2): what one turn of one ask's app code hands down
//! to the kernel. A call's handler hands down the writes it has made each
//! time it yields, with how the turn ended. The kernel judges each write
//! as an ordinary write, with only the guard it carries
//! (`writer-judging.9`).
//!
//! | # | Field | Bytes |
//! |---|---|---|
//! | 1 | group | 18 bytes: the resource id, 16, then the group number as a `u16`; all 18 zero for group "none", a root call's |
//! | 2 | link and ask number | a `u32`, then a `varint`: the ask this answers |
//! | 3 | outcome | `u8`: 0 the handler goes on, 1 it ended, 2 the app code refused; bit 7 beside it, taken whole; bit 6 beside 1, places |
//! | 4 | refusal code | `u8`, only after outcome 2; a code SHAPES 11.7 names, never 0 |
//! | 5 | reason or result | a value, only after outcome 1 (the return value) or 2 (the reason) |
//! | 8 | places | a slot list, as SHAPES 7.5 field 15, only with bit 6 |
//! | 7 | checks | a `varint` count, only with bit 7, after fields 4 and 5; 0 until methods that act alone draw the kinds (spec/STEPS.md) |
//! | 6 | changes | a `varint` count, always there, 0 when no change follows, and 0 after a refusal code other than `threw`; then each change: its number in the run, a `varint` from 1, then one write as SHAPES 7.5 fields 14, 15 and 16 (an op) |
//!
//! The fields come in this order, each at its place, with nothing between
//! them. Fields 4 and 5 carry no flag of their own: the outcome alone says
//! whether they are there. A change's write is one write as an ask holds it
//! ([`crate::ask::Write`]), so its change's bytes are a record's field 11
//! as they stand, and the kernel copies them into the record once. A
//! change has none of an ask's own numbers: the kernel puts a handler's
//! write in the slot leader's stream (`stream-numbers.12`). The changes of
//! one hand-in need not share a partition.
//!
//! **Taken whole** (field 3's bit 7; spec/SURFACE.md 5.8 picks 7 and 8):
//! the kernel judges the changes as one, all or none, and they share a
//! partition. Field 7, a count of checks, sits between fields 5 and 6, as
//! an ask's field 19 sits after its field 8; slice 4's A9 draws the check
//! kinds, so until then the read refuses a count above 0, and refuses bit
//! 7 on group "none" ([`Refused::BadHand`]). **Places** (bit 6) are where
//! the run's own asks wrote (spec/METHODS.md pick 20).
//!
//! **The number in the run** names a change in its answer (SHAPES 10.3
//! kind 9). The read checks what one hand-in's bytes can show: no number
//! is 0, and each is above the one before it in the same hand-in
//! ([`Refused::BadHand`]). The numbers need not be next to each other.
//! That they are also above the numbers of the run's earlier hand-ins
//! needs the run's last number, which no hand-in carries, so the kernel
//! checks that.
//!
//! **No mark.** A handler's write goes in the slot leader's stream, which
//! is no deriver reader's, and a deriver's writes go down as own asks. So
//! a change's kind byte has bit 6 clear: a marked write is refused
//! ([`Refused::BadMark`]), and so is a bare mark ([`Refused::BadKind`]),
//! as [`Reader::ask_write`] refuses one.
//!
//! **A touch or a room write** (op kind 6; more-flags bit 6) is a change
//! like any other, in its ask's form, but for one hand-in: one taken whole
//! holds neither ([`Refused::BadOp`], [`Refused::BadRoom`]). Each logs rows
//! its bytes do not hold, so it is measured only as it is judged
//! ([`HandIn::grows`]; spec/METHODS.md pick 23), and a hand-in taken whole
//! is never split.
//!
//! **No tie.** A change is in the slot leader's own stream, stream 0, which
//! no lease binds, so a change with more-flags bit 1 is refused
//! ([`Refused::BadKind`]; spec/SURFACE.md 5.17).
//!
//! **Group "none"** is all 18 bytes of field 1 zero ([`Head::no_group`]).
//! A root call has no group and hands down only its end, so a hand-in of
//! group "none" has one legal form: outcome 1 or 2, and a count of 0. The
//! read refuses group "none" with outcome 0 or with a change
//! ([`Refused::BadHand`]). Any other 18 bytes name a group; whether that
//! group exists is the caller's to know.
//!
//! **The refusal code is one SHAPES 11.7 names, and only `threw` comes
//! with changes.** The read holds both ([`Refused::BadHand`]). A hand-in's
//! code goes out in an `ANSWER`, whose reader refuses a code 11.7 does not
//! name ([`crate::code::is_named`]), and 0 means done, so no refusal has
//! it. After a code other than `threw` ([`THREW`]) the count is 0. A
//! reason follows every code, also one whose `ANSWER` has no reason field
//! ([`crate::answer::has_reason`]): it is dropped (SHAPES 10.2).
//!
//! **The writers** append to a buffer the caller gives: [`put_hand_in`]
//! writes fields 1 to 5 and the count, then each change is its number
//! ([`put_number`]) and its write ([`crate::ask::put_ask_write`]). They
//! allocate nothing beyond that buffer, and write what they are given,
//! legal or not; the strict read is the check.
//!
//! **The read** is strict and in place: every part it gives is a slice of
//! the bytes read, and it allocates nothing beyond the room for keys it is
//! given. [`read`] takes one hand-in's bytes, as the kernel's door does, and
//! refuses a byte after the last change ([`Refused::Trailing`]).
//! [`Reader::hand_in`] reads one from the front of some bytes and leaves
//! the rest. Both refuse by name what SHAPES 10.2 makes illegal, and all
//! that the readers of a value and of an ask's write refuse. A refused
//! read leaves the reader where it was. A hand-in of a group with outcome
//! 0 and no change says nothing; its bytes still read.
//!
//! **Once read, the changes are walked by their structure.** The read
//! checks every change before it gives a hand-in, so a hand-in is judged
//! whole or not at all. The walk ([`HandIn::writes`]) then steps over each
//! value with no UTF-8 check and no check for a key named twice, which the
//! read made, as a read batch's walk does.

use alloc::vec::Vec;

use crate::ask::Write;
use crate::code::{is_named, DONE, THREW};
use crate::cursor::Slots;
use crate::num::{put_u16, put_u32, put_varint, Reader};
use crate::op::Op;
use crate::value::Keys;
use crate::Refused;

/// Outcome 0: the handler goes on.
const OUTCOME_GOES: u8 = 0;
/// Outcome 1: the handler or the rule ended; the return value follows.
const OUTCOME_ENDED: u8 = 1;
/// Outcome 2: the app code refused; a refusal code and its reason follow.
const OUTCOME_REFUSED: u8 = 2;

/// Field 3's bit 7: the hand-in is taken whole or not at all, and field 7,
/// its count of checks, follows field 5 (spec/SURFACE.md 5.8 pick 7).
const WHOLE: u8 = 0x80;

/// Field 3's bit 6: field 8 follows field 5.
const PLACED: u8 = 0x40;

/// A hand-in's fields 1 and 2: the group whose log takes it, and the ask it
/// answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Head {
    /// Field 1's resource id: 16 bytes.
    pub resource: [u8; 16],
    /// Field 1's group number. The home group is 0.
    pub group: u16,
    /// Field 2's link: the link the ask came up with.
    pub link: u32,
    /// Field 2's ask number: the ask's own number on that link (SHAPES 7.5
    /// field 1).
    pub ask: u64,
}

impl Head {
    /// A head that names group "none", for a root call's end: field 1 all
    /// zero, then the ask it answers.
    #[inline]
    #[must_use]
    pub const fn of_no_group(link: u32, ask: u64) -> Head {
        Head { resource: [0; 16], group: 0, link, ask }
    }

    /// Whether field 1 is group "none": all 18 bytes zero, a zero resource
    /// id and group number 0. No group has that name.
    #[inline]
    #[must_use]
    pub const fn no_group(&self) -> bool {
        self.group == 0 && u128::from_le_bytes(self.resource) == 0
    }
}

/// How the turn ended (SHAPES 10.2 fields 3 to 5). A value is its bytes, as
/// SHAPES 4 holds it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome<'a> {
    /// 0: the handler goes on. No field 4 and no field 5.
    Goes,
    /// 1: the handler or the rule ended, with this return value: undefined
    /// (tag 2) when it returned nothing.
    Ended(&'a [u8]),
    /// 2: the app code refused.
    Refused {
        /// Field 4: the code the app code gave, by SHAPES 11.7's draft
        /// numbers. In a hand-in read it is one 11.7 names, never 0, and
        /// [`THREW`] if a change follows.
        code: u8,
        /// Field 5: the reason, a value.
        reason: &'a [u8],
    },
}

/// Appends a hand-in's fields 1 to 5 and field 6's count: the group, the
/// ask it answers, how the turn ended, and `count`, how many changes the
/// caller appends after. Each change is then its number in the run
/// ([`put_number`]) and its write ([`crate::ask::put_ask_write`]).
///
/// It writes what it is given, legal or not; the strict read is the check.
pub fn put_hand_in(out: &mut Vec<u8>, head: &Head, outcome: Outcome<'_>, count: u64) {
    put_hand_in_as(out, head, outcome, None, false, count);
}

/// [`put_hand_in`] with field 8, `places`, a slot list, when given, and
/// taken whole when `whole`: a count of 0 checks (slice 4's A9 draws the
/// kinds) before field 6's.
pub fn put_hand_in_as(
    out: &mut Vec<u8>,
    head: &Head,
    outcome: Outcome<'_>,
    places: Option<&[u8]>,
    whole: bool,
    count: u64,
) {
    let bits = if whole { WHOLE } else { 0 } | if places.is_some() { PLACED } else { 0 };
    out.extend_from_slice(&head.resource);
    put_u16(out, head.group);
    put_u32(out, head.link);
    put_varint(out, head.ask);
    match outcome {
        Outcome::Goes => out.push(OUTCOME_GOES | bits),
        Outcome::Ended(result) => {
            out.push(OUTCOME_ENDED | bits);
            out.extend_from_slice(result);
        }
        Outcome::Refused { code, reason } => {
            out.push(OUTCOME_REFUSED | bits);
            out.push(code);
            out.extend_from_slice(reason);
        }
    }
    if let Some(places) = places {
        out.extend_from_slice(places);
    }
    if whole {
        put_varint(out, 0);
    }
    put_varint(out, count);
}

/// Appends one change's number in the run (SHAPES 10.2 field 6). The
/// change's write comes right after it.
#[inline]
pub fn put_number(out: &mut Vec<u8>, number: u64) {
    put_varint(out, number);
}

/// One change of a hand-in (SHAPES 10.2 field 6), read in place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HandWrite<'a> {
    /// Its number in the run, which the write's answer names: 1 or more,
    /// and above the number of the change before it in the same hand-in.
    pub number: u64,
    /// The write, as an ask holds one. Never marked.
    pub write: Write<'a>,
}

/// A walk over a hand-in's changes, in order, each read in place by its
/// structure. It is made only by the strict read, which read every change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Writes<'a> {
    left: u64,
    rest: &'a [u8],
}

impl<'a> Writes<'a> {
    /// How many changes are left to walk: all of them, for a walk not
    /// begun.
    #[inline]
    #[must_use]
    pub const fn left(&self) -> u64 {
        self.left
    }

    /// The bytes of the changes left to walk, as they were read.
    #[inline]
    #[must_use]
    pub const fn bytes(&self) -> &'a [u8] {
        self.rest
    }
}

/// One change, by its structure, from the front of `r`.
fn change_by_structure<'a>(r: &mut Reader<'a>) -> Result<HandWrite<'a>, Refused> {
    let number = r.varint()?;
    let write = r.ask_write_by_structure()?;
    Ok(HandWrite { number, write })
}

impl<'a> Iterator for Writes<'a> {
    type Item = HandWrite<'a>;

    fn next(&mut self) -> Option<HandWrite<'a>> {
        if self.left == 0 {
            return None;
        }
        // The hand-in's read read every change strictly, so this read gives
        // one. Were it ever to fail, the walk ends; it never panics.
        let mut r = Reader::new(self.rest);
        match change_by_structure(&mut r) {
            Ok(change) => {
                self.rest = r.rest();
                self.left -= 1;
                Some(change)
            }
            Err(_) => {
                self.left = 0;
                None
            }
        }
    }
}

/// A hand-in, read strictly, in place. It is made only by the strict read,
/// so every change in it reads, and its bytes are in their one legal form.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HandIn<'a> {
    head: Head,
    outcome: Outcome<'a>,
    places: Option<Slots<'a>>,
    whole: bool,
    grows: bool,
    writes: Writes<'a>,
    bytes: &'a [u8],
}

impl<'a> HandIn<'a> {
    /// Fields 1 and 2: the group, and the ask this answers.
    #[inline]
    #[must_use]
    pub const fn head(&self) -> Head {
        self.head
    }

    /// Fields 3 to 5: how the turn ended.
    #[inline]
    #[must_use]
    pub const fn outcome(&self) -> Outcome<'a> {
        self.outcome
    }

    /// Field 8: where the run's own asks wrote, if the end says.
    #[must_use]
    pub const fn places(&self) -> Option<Slots<'a>> {
        self.places
    }

    /// Field 3's bit 7: taken whole or not at all, its count of checks 0.
    #[inline]
    #[must_use]
    pub const fn whole(&self) -> bool {
        self.whole
    }

    /// Whether a change of it is a merge, a room write (spec/SURFACE.md
    /// 5.9) or a touch (5.13), whose records are more than its bytes say,
    /// so the kernel's cap measures each change before it is judged.
    #[inline]
    #[must_use]
    pub const fn grows(&self) -> bool {
        self.grows
    }

    /// Field 6's count: how many changes it holds.
    #[inline]
    #[must_use]
    pub const fn count(&self) -> u64 {
        self.writes.left
    }

    /// A walk over its changes, in order, each read by its structure: the
    /// read checked them all strictly already.
    #[inline]
    #[must_use]
    pub const fn writes(&self) -> Writes<'a> {
        self.writes
    }

    /// The whole hand-in's bytes, as read.
    #[inline]
    #[must_use]
    pub const fn bytes(&self) -> &'a [u8] {
        self.bytes
    }
}

impl<'a> Reader<'a> {
    /// One hand-in, read strictly, in place, from the front of the bytes
    /// left. `keys` is the room its values keep a wide object's keys in
    /// ([`Keys`]).
    ///
    /// # Errors
    /// [`Refused::BadHand`] for an outcome other than 0 to 2 (bits 6 and 7
    /// aside), for bit 6 but on outcome 1, for bit 7 on group "none" or a
    /// whole hand-in's count
    /// of checks above 0, for a refusal
    /// code of 0 or one SHAPES 11.7 does not name, for a change after a
    /// refusal code other than `threw`, for a change's number of 0 or not
    /// above the number before it, and for group "none" with outcome 0 or
    /// with a change;
    /// [`Refused::BadMark`] for a marked write, once the write has read;
    /// [`Refused::BadOp`] and [`Refused::BadRoom`] for a touch and a room
    /// write in a hand-in taken whole; [`Refused::BadKind`] for a tie;
    /// [`Refused::PastEnd`] for bytes that end inside a field or before the
    /// count of changes does; and as [`Reader::varint`], [`Reader::value`]
    /// and [`Reader::ask_write`] for its parts, a bare mark among them
    /// ([`Refused::BadKind`]). A refused read leaves the reader where it
    /// was.
    pub fn hand_in(&mut self, keys: &mut Keys) -> Result<HandIn<'a>, Refused> {
        let mut r = *self;
        let mut resource = [0u8; 16];
        resource.copy_from_slice(r.take(16)?);
        let group = r.u16()?;
        let link = r.u32()?;
        let ask = r.varint()?;
        let head = Head { resource, group, link, ask };
        // Group "none" hands down only an end: outcome 1 or 2, no change.
        let none = head.no_group();
        let byte = r.u8()?;
        // Bit 7: taken whole, never on group "none", which logs nothing.
        let whole = byte & WHOLE != 0;
        if whole && none {
            return Err(Refused::BadHand);
        }
        let placed = byte & PLACED != 0;
        let outcome = match byte & !(WHOLE | PLACED) {
            OUTCOME_GOES if none => return Err(Refused::BadHand),
            OUTCOME_GOES => Outcome::Goes,
            OUTCOME_ENDED => Outcome::Ended(r.value(keys)?),
            OUTCOME_REFUSED => match r.u8()? {
                // A refusal's code is one 11.7 names: 0 means done, and an
                // `ANSWER` carries no other.
                code if code == DONE || !is_named(code) => return Err(Refused::BadHand),
                code => Outcome::Refused { code, reason: r.value(keys)? },
            },
            _ => return Err(Refused::BadHand),
        };
        // Only an end with a return value names places.
        if placed && !matches!(outcome, Outcome::Ended(_)) {
            return Err(Refused::BadHand);
        }
        let places = if placed { Some(r.places()?) } else { None };
        // Field 7, a whole hand-in's checks: A9 draws their kinds, so until
        // then the count is 0.
        if whole && r.varint()? != 0 {
            return Err(Refused::BadHand);
        }
        let count = r.varint()?;
        if none && count != 0 {
            return Err(Refused::BadHand);
        }
        // Only `threw` comes with changes: after any other code, none.
        if count != 0 && matches!(outcome, Outcome::Refused { code, .. } if code != THREW) {
            return Err(Refused::BadHand);
        }
        let first = r;
        // Each change takes a byte at least, so a count past the bytes left
        // ends in a refusal, never in a long loop.
        let mut last = 0;
        let mut grows = false;
        for _ in 0..count {
            // From 1, and rising: above the number before it.
            let number = r.varint()?;
            if number <= last {
                return Err(Refused::BadHand);
            }
            last = number;
            let w = r.ask_write(keys)?;
            if w.marked {
                return Err(Refused::BadMark);
            }
            // A room write, and a touch: not in one taken whole (the
            // module's "A touch or a room write").
            let touch = w.op == Some(Op::Touch);
            if whole && (w.room || touch) {
                return Err(if w.room { Refused::BadRoom } else { Refused::BadOp });
            }
            // No tie: stream 0 has no lease (spec/SURFACE.md 5.17).
            if w.tie {
                return Err(Refused::BadKind);
            }
            grows |= w.room | touch | (w.op == Some(Op::Merge));
        }
        let writes = Writes { left: count, rest: r.since(first) };
        let bytes = r.since(*self);
        *self = r;
        Ok(HandIn { head, outcome, places, whole, grows, writes, bytes })
    }
}

/// One hand-in: all of `bytes`, read strictly, as the kernel's door takes
/// one (the kernel's design, 2.4). `keys` is the room its values keep a
/// wide object's keys in ([`Keys`]).
///
/// # Errors
/// [`Refused::Trailing`] for a byte after the last change, and as
/// [`Reader::hand_in`].
pub fn read<'a>(bytes: &'a [u8], keys: &mut Keys) -> Result<HandIn<'a>, Refused> {
    let mut r = Reader::new(bytes);
    let hand = r.hand_in(keys)?;
    if !r.is_done() {
        return Err(Refused::Trailing);
    }
    Ok(hand)
}
