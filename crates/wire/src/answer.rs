//! `ANSWER` (SHAPES 7.5): a server's answer to one ask.
//!
//! | # | Field | Bytes | When |
//! |---|---|---|---|
//! | 1 | ask number | `varint` | always |
//! | 2 | stage | `u8`, 0 until stages 1 and 2 are built (11.6) | always |
//! | 3 | code | `u8`: 0 done, else a refusal code (11.7) | always |
//! | 4 | version | a position | flag bit 3 |
//! | 5 | skipped | flag bit 0, no byte | |
//! | 6 | retry after | `varint`, milliseconds | code `no-leader`, `moved`, `retry` or 70 to 89 |
//! | 7 | where | `text` | code `moved` |
//! | 8 | current | a position | code `conflict` or `fenced` |
//! | 9 | reason | `text`, one byte or more | flag bit 6 |
//! | 10 | result | a value | flag bit 2, with code 0 |
//! | 12 | resource check answer | see below | flag bit 1 |
//! | 13 | home incarnation | `varint` | code `wrong-cluster` |
//! | 14 | grant | `varint`, 1 or more | flag bit 4 |
//! | 15 | places | a slot list, as [`crate::cursor`]'s fields 4 to 6, at most 16 slots | flag bit 5 |
//! | 16 | item | `varint` | flag bit 2, with a refusal's code |
//!
//! The bytes say which fields follow, so a reader needs no memory of the
//! ask; none has number 11. **One legal form**: bits 0, 3 and 5 only with code 0, bit 6 only with another, and at
//! most one of 0, 3 and 5; bits 2 and 3 together are an op's done answer,
//! its version and its result; bit 1 never with `wrong-cluster` (124),
//! since a failed check is answered with it clear.
//! Flags that do not fit are refused ([`Refused::BadFlags`]).
//!
//! **Field 14**, the grant (V5-99; spec/SURFACE.md 5.19 pick 7): the most
//! writes the client keeps unanswered to the answering group, which its
//! leader puts on an answer to a write, whatever its code. It rides beside
//! an [`Answer`], not in it ([`put_granted`] with a [`Grant`], [`granted`]),
//! so a maker of an answer that gives none names no field for it. A grant
//! of 0 is refused ([`Refused::BadCount`]): a grant always admits one
//! write. The code is 0 or one of the 77 11.7 names
//! ([`crate::code::is_named`]), else [`Refused::BadCode`]: the code says
//! which of fields 6 to 8 and 13 follow, so it is must-understand (SHAPES
//! 7.5 field 3, 11.11), and a new code comes with a new protocol version.
//!
//! **Field 15**, the places (spec/METHODS.md pick 20): where a call's run
//! wrote, each slot's last version there; a count of 0 for more than this
//! names. It goes as its bytes ([`Reader::places`] walks them).
//!
//! **Field 16**, the item (spec/SURFACE.md 5.8 pick 12): on a refusal of a
//! batch for one of its writes, that write's place, from 0.
//!
//! **Field 12**, in order: the resource id (`id16`); the protocol version
//! (`u8`); the home group's incarnation (`varint`); the layout, a `varint`
//! count of runs, each a first slot (`u16`), a length (`varint`),
//! a group number (`u16`) and the slot's version as four zero bytes
//! ([`Refused::NotZero`]); the groups, a `varint` count, each a group
//! number (`u16`), an incarnation (`varint`), a `varint` count of members,
//! each a peer id (`u64`), a member id (`id16`) and an address (`text`),
//! then the leader hint, a member index (`u8`), 255 for none.
//!
//! **The layout's one legal form** (SHAPES 7.5 field 12): the client's
//! whole map. Section 8's slot table leaves out the slots of the home
//! group, group 0; field 12 does not, since a map that could name group
//! 0's slots or leave them out would have two forms, and the client routes
//! from it with no rule for gaps. Its runs cover slots 0 to 4,095 once
//! each, in order, from slot 0, each holding a slot or more; two runs next
//! to each other name two groups, since one group's two runs would be a
//! second form of one run; the groups' numbers strictly rise; and every
//! run names a group the list holds. A group's members strictly rise by
//! peer id, so one group has one form and its leader hint one index (a
//! builder's reading, sent to SHAPES). Any other layout is refused
//! ([`Refused::BadLayout`]). A leader hint is below its group's count of
//! members, or 255 ([`Refused::BadCode`]).

use alloc::vec::Vec;

use crate::code::{is_named, CONFLICT, FENCED, MOVED, NO_LEADER, RETRY};
use crate::frame::{begin_message, end_message, ANSWER};
use crate::num::{ix, ix8, put_u16, put_u64, put_varint, varint_into, Reader};
use crate::slot::SLOTS;
use crate::text::put_text;
use crate::value::Keys;
use crate::version::{put_position, Version};
use crate::Refused;

/// Flag bit 0: skipped (field 5).
pub const SKIPPED: u8 = 1;
/// Flag bit 1: the resource check's answer follows (field 12).
pub const HAS_CHECK: u8 = 1 << 1;
/// Flag bit 2: with done a result follows (field 10), with a refusal the
/// place of the write refused (field 16).
pub const HAS_RESULT: u8 = 1 << 2;
/// Flag bit 3: a version follows (field 4).
pub const HAS_VERSION: u8 = 1 << 3;
/// Flag bit 4: a grant follows (field 14).
pub const HAS_GRANT: u8 = 1 << 4;
/// Flag bit 5: a call's places follow (field 15).
pub const HAS_PLACES: u8 = 1 << 5;
/// Flag bit 6: a refusal's reason follows (field 9), of one byte or more.
pub const HAS_REASON: u8 = 1 << 6;

pub use crate::code::{DONE, LAPSED, THREW, WRONG_CLUSTER};
/// A leader hint that names no member.
pub const NO_LEADER_HINT: u8 = 255;

/// Whether a code carries field 6, retry after: `no-leader`, `moved`,
/// `retry` and the "not now" codes, 70 to 89.
#[must_use]
pub const fn has_retry(code: u8) -> bool {
    matches!(code, NO_LEADER..=RETRY | 70..=89)
}

/// Whether a code carries field 7, where: `moved`.
#[must_use]
pub const fn has_where(code: u8) -> bool {
    code == MOVED
}

/// Whether a code carries field 8, current: `conflict` and `fenced`.
#[must_use]
pub const fn has_current(code: u8) -> bool {
    matches!(code, CONFLICT | FENCED)
}

/// One run of a layout (field 12, part 4): `len` slots from `first`, held
/// by group `group`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Run {
    /// The run's first slot.
    pub first: u16,
    /// How many slots it holds.
    pub len: u64,
    /// The group that holds them.
    pub group: u16,
}

/// One member of a group (field 12, part 5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Member<'a> {
    /// The member's peer id.
    pub peer: u64,
    /// Its member id.
    pub id: [u8; 16],
    /// Its address.
    pub address: &'a str,
}

/// One group (field 12, part 5), to write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Group<'a> {
    /// The group's number.
    pub number: u16,
    /// Its incarnation.
    pub incarnation: u64,
    /// Its members.
    pub members: &'a [Member<'a>],
    /// The leader hint: an index into `members`, 255 for none.
    pub leader: u8,
}

/// What rows a resource holds (field 12, part 6; `resource-shape.1`): its
/// first open's word, which its log keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Shape {
    /// Rows, each a partition of its own.
    Rows = 0,
    /// A stream: records and no rows.
    Stream = 1,
    /// Rows in groups: a partition is a room, and a row's key has two steps.
    Grouped = 2,
}

impl Shape {
    /// As [`crate::ask::Ask::fits`], what a mark and a hint fit, which name
    /// no row.
    pub const ALL: u8 = 0b111;

    /// The shapes, shape `s` as bit `s`, that a call at a path of `steps`
    /// row steps fits: none is the root and one a partition, in each.
    #[inline]
    #[must_use]
    pub const fn of_call(steps: u64) -> u8 {
        match steps {
            0 | 1 => Shape::ALL,
            2 => 1 << Shape::Grouped as u8,
            _ => 0,
        }
    }

    /// The shapes a write whose row key has `steps` steps fits; a `room`
    /// write's one step is its room.
    #[inline]
    #[must_use]
    pub const fn of_write(steps: u64, room: bool) -> u8 {
        match (steps, room) {
            (2, false) | (1, true) => 1 << Shape::Grouped as u8,
            (1, false) => 1 << Shape::Rows as u8 | 1 << Shape::Stream as u8,
            _ => 0,
        }
    }

    /// Whether this is one of `shapes`.
    #[inline]
    #[must_use]
    pub const fn is_in(self, shapes: u8) -> bool {
        shapes >> self as u8 & 1 == 1
    }
}

/// Appends a resource check's answer (field 12) as it stands. It writes
/// what it is given; the read is the check.
pub fn put_check_answer(
    out: &mut Vec<u8>,
    resource: &[u8; 16],
    (version, incarnation): (u8, u64),
    layout: &[Run],
    groups: &[Group<'_>],
    shape: Shape,
) {
    out.extend_from_slice(resource);
    out.push(version);
    put_varint(out, incarnation);
    put_varint(out, crate::num::len64(layout));
    for run in layout {
        put_u16(out, run.first);
        put_varint(out, run.len);
        put_u16(out, run.group);
        out.extend_from_slice(&[0; 4]);
    }
    put_varint(out, crate::num::len64(groups));
    for g in groups {
        put_u16(out, g.number);
        put_varint(out, g.incarnation);
        put_varint(out, crate::num::len64(g.members));
        for m in g.members {
            put_u64(out, m.peer);
            out.extend_from_slice(&m.id);
            put_text(out, m.address);
        }
        out.push(g.leader);
    }
    out.push(shape as u8);
}

/// A resource check's answer, read strictly (field 12).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CheckAnswer<'a> {
    /// Part 1: the resource id.
    pub resource: [u8; 16],
    /// Part 2: the protocol version.
    pub version: u8,
    /// Part 3: the home group's incarnation.
    pub incarnation: u64,
    /// Part 4: the layout's runs, as a walk.
    pub layout: Layout<'a>,
    /// Part 5: the groups, as a walk.
    pub groups: Groups<'a>,
    /// Part 6: what rows it holds.
    pub shape: Shape,
    /// The whole field's bytes, as read, so a writer can copy them.
    pub bytes: &'a [u8],
}

/// A layout's runs, read strictly, as a walk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout<'a> {
    left: u64,
    r: Reader<'a>,
}

impl Iterator for Layout<'_> {
    type Item = Run;

    fn next(&mut self) -> Option<Run> {
        if self.left == 0 {
            return None;
        }
        let run = self.r.layout_run().ok()?;
        self.left -= 1;
        Some(run)
    }
}

/// The groups of a check's answer, read strictly, as a walk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Groups<'a> {
    left: u64,
    r: Reader<'a>,
}

/// One group, read: its members as a walk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GroupRead<'a> {
    /// The group's number.
    pub number: u16,
    /// Its incarnation.
    pub incarnation: u64,
    /// Its members.
    pub members: Members<'a>,
    /// The leader hint, below the members' count, or 255.
    pub leader: u8,
}

/// A group's members, read strictly, as a walk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Members<'a> {
    left: u64,
    r: Reader<'a>,
}

impl<'a> Iterator for Groups<'a> {
    type Item = GroupRead<'a>;

    fn next(&mut self) -> Option<GroupRead<'a>> {
        if self.left == 0 {
            return None;
        }
        let g = self.r.group_read().ok()?;
        self.left -= 1;
        Some(g)
    }
}

impl<'a> Iterator for Members<'a> {
    type Item = Member<'a>;

    fn next(&mut self) -> Option<Member<'a>> {
        if self.left == 0 {
            return None;
        }
        let m = self.r.member().ok()?;
        self.left -= 1;
        Some(m)
    }
}

impl<'a> Reader<'a> {
    /// One layout run: its first slot, length, group and four zero bytes.
    pub(crate) fn layout_run(&mut self) -> Result<Run, Refused> {
        let mut r = *self;
        let first = r.u16()?;
        let len = r.varint()?;
        let group = r.u16()?;
        if r.u32()? != 0 {
            return Err(Refused::NotZero);
        }
        *self = r;
        Ok(Run { first, len, group })
    }

    /// `count` layout runs: each starts where the last ended, from slot 0,
    /// holds a slot or more, and names another group than the run before it.
    /// Gives the slot after the last and the last's group.
    pub(crate) fn layout_runs(&mut self, count: u64) -> Result<(u64, Option<u16>), Refused> {
        let (mut next, mut before) = (0u64, None);
        for _ in 0..count {
            let run = self.layout_run()?;
            if u64::from(run.first) != next
                || run.len == 0
                || run.len > u64::from(SLOTS) - next
                || before == Some(run.group)
            {
                return Err(Refused::BadLayout);
            }
            before = Some(run.group);
            next += run.len;
        }
        Ok((next, before))
    }

    /// One member: its peer id, member id and address.
    fn member(&mut self) -> Result<Member<'a>, Refused> {
        let mut r = *self;
        let peer = r.u64()?;
        let id = r.take16()?;
        let address = r.text()?;
        *self = r;
        Ok(Member { peer, id, address })
    }

    /// One group: its number, incarnation, members and leader hint.
    fn group_read(&mut self) -> Result<GroupRead<'a>, Refused> {
        let mut r = *self;
        let number = r.u16()?;
        let incarnation = r.varint()?;
        let count = r.varint()?;
        let first = r;
        // The members strictly rise by peer id, then by address, since the
        // servers of one folder are one member: one group, one form.
        let mut before: Option<(u64, &str)> = None;
        for _ in 0..count {
            let m = r.member()?;
            if before.is_some_and(|b| (m.peer, m.address) <= b) {
                return Err(Refused::BadLayout);
            }
            before = Some((m.peer, m.address));
        }
        let members = Members { left: count, r: Reader::new(r.since(first)) };
        let leader = r.u8()?;
        if leader != NO_LEADER_HINT && u64::from(leader) >= count {
            return Err(Refused::BadCode);
        }
        *self = r;
        Ok(GroupRead { number, incarnation, members, leader })
    }

    /// A resource check's answer (SHAPES 7.5 field 12), in its one legal
    /// form.
    ///
    /// # Errors
    /// [`Refused::NotZero`] for a slot version that is not 0; [`Refused::BadLayout`] for a layout in any form but its one
    /// legal form (a run of no slot, a gap, an overlap, a run past slot
    /// 4,095, a layout that ends short, two touching runs of one group,
    /// groups whose numbers do not strictly rise, a group whose members do
    /// not strictly rise by peer id and then address, or a run whose group is
    /// not listed); [`Refused::BadCode`] for a leader hint past its
    /// members or a shape past the last; and as the readers of each part.
    pub fn check_answer(&mut self) -> Result<CheckAnswer<'a>, Refused> {
        let mut r = *self;
        let resource = r.take16()?;
        let version = r.u8()?;
        let incarnation = r.varint()?;
        // The last run ends at slot 4,095, so the layout covers every slot
        // once, in the one form with no run split in two.
        let runs = r.varint()?;
        let first = r;
        if r.layout_runs(runs)?.0 != u64::from(SLOTS) {
            return Err(Refused::BadLayout);
        }
        let layout = Layout { left: runs, r: Reader::new(r.since(first)) };
        // The groups, their numbers strictly rising; each run's group is
        // one of them. A group's number is a `u16`, so one bit a number
        // marks it listed.
        let count = r.varint()?;
        let first = r;
        let mut listed = [0u64; 1024];
        let mut last: Option<u16> = None;
        for _ in 0..count {
            let g = r.group_read()?;
            if last.is_some_and(|l| g.number <= l) {
                return Err(Refused::BadLayout);
            }
            last = Some(g.number);
            listed[ix(u32::from(g.number >> 6))] |= 1 << (g.number & 63);
        }
        if layout.into_iter().any(|run| listed[ix(u32::from(run.group >> 6))] & (1 << (run.group & 63)) == 0) {
            return Err(Refused::BadLayout);
        }
        let groups = Groups { left: count, r: Reader::new(r.since(first)) };
        let shape = match r.u8()? {
            0 => Shape::Rows,
            1 => Shape::Stream,
            2 => Shape::Grouped,
            _ => return Err(Refused::BadCode),
        };
        let bytes = r.since(*self);
        *self = r;
        Ok(CheckAnswer { resource, version, incarnation, layout, groups, shape, bytes })
    }
}

/// An `ANSWER`, read strictly, or to write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Answer<'a> {
    /// Field 1: which ask this answers.
    pub ask: u64,
    /// Field 2: the stage, 0 until stages 1 and 2 are built.
    pub stage: u8,
    /// Field 3: 0 done, else a refusal code.
    pub code: u8,
    /// Field 4, flag bit 3.
    pub version: Option<Version>,
    /// Field 5, flag bit 0.
    pub skipped: bool,
    /// Field 6, with the codes [`has_retry`] names.
    pub retry_after: Option<u64>,
    /// Field 7, with `moved`.
    pub moved_to: Option<&'a str>,
    /// Field 8, with `conflict` and `fenced`.
    pub current: Option<Version>,
    /// Field 9, flag bit 6: why, on a refusal. An empty one is not written.
    pub reason: Option<&'a str>,
    /// Field 10, flag bit 2: a value's bytes.
    pub result: Option<&'a [u8]>,
    /// Field 12, flag bit 1.
    pub check: Option<CheckAnswer<'a>>,
    /// Field 13, with `wrong-cluster`: the answering server's home group's
    /// incarnation for the checked name, 0 when it holds no copy
    /// (spec/HEAL.md 2.15).
    pub home: Option<u64>,
    /// Field 15, flag bit 5: a slot list's bytes ([`Reader::places`]).
    pub places: Option<&'a [u8]>,
    /// Field 16, flag bit 2: on a batch's refusal, its write refused.
    pub item: Option<u64>,
}

impl Answer<'_> {
    /// An answer of `code` to ask `ask`, every other field empty.
    pub const fn of(ask: u64, code: u8) -> Self {
        Answer {
            ask,
            stage: 0,
            code,
            version: None,
            skipped: false,
            retry_after: None,
            moved_to: None,
            current: None,
            reason: None,
            result: None,
            check: None,
            home: None,
            places: None,
            item: None,
        }
    }
}

/// Appends an `ANSWER` message with no grant. The flags come from the
/// fields given; fields 6 to 8 and 13 are written when the code calls for
/// them, as 0 or empty when not given, and not written when it does not.
/// A check's answer is copied as it was read ([`CheckAnswer::bytes`]).
///
/// # Errors
/// As [`end_message`]: a body past a `u32`'s count of bytes.
pub fn put_answer(out: &mut Vec<u8>, a: &Answer<'_>) -> Result<(), Refused> {
    put_granted(out, a, None)
}

/// Field 14's bytes: a grant's `varint`, worked out once for every answer
/// that carries it ([`put_granted`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grant {
    bytes: [u8; 10],
    len: u8,
}

impl Grant {
    /// Grant `g`'s bytes. It writes what it is given; the read is the
    /// check, which refuses 0.
    #[must_use]
    pub fn new(g: u64) -> Self {
        let mut bytes = [0; 10];
        let len = varint_into(&mut bytes, g).to_le_bytes()[0];
        Grant { bytes, len }
    }
}

/// [`put_answer`] with field 14, the grant, when one is given. It writes
/// what it is given; the read is the check.
///
/// # Errors
/// As [`put_answer`].
pub fn put_granted(out: &mut Vec<u8>, a: &Answer<'_>, grant: Option<&Grant>) -> Result<(), Refused> {
    let reason = a.reason.filter(|r| !r.is_empty());
    let flags = if a.skipped { SKIPPED } else { 0 }
        | if a.check.is_some() { HAS_CHECK } else { 0 }
        | if a.result.is_some() || a.item.is_some() { HAS_RESULT } else { 0 }
        | if a.version.is_some() { HAS_VERSION } else { 0 }
        | if grant.is_some() { HAS_GRANT } else { 0 }
        | if a.places.is_some() { HAS_PLACES } else { 0 }
        | if reason.is_some() { HAS_REASON } else { 0 };
    let at = begin_message(out, ANSWER, flags);
    put_varint(out, a.ask);
    out.push(a.stage);
    out.push(a.code);
    if let Some(v) = a.version {
        put_position(out, v);
    }
    if has_retry(a.code) {
        put_varint(out, a.retry_after.unwrap_or(0));
    }
    if has_where(a.code) {
        put_text(out, a.moved_to.unwrap_or(""));
    }
    if has_current(a.code) {
        put_position(out, a.current.unwrap_or(Version::ZERO));
    }
    if let Some(why) = reason {
        put_text(out, why);
    }
    if let Some(value) = a.result {
        out.extend_from_slice(value);
    }
    if let Some(c) = a.check {
        out.extend_from_slice(c.bytes);
    }
    if a.code == WRONG_CLUSTER {
        put_varint(out, a.home.unwrap_or(0));
    }
    // A grant as fero sets it, 1 to 512, is one byte or two, each put as
    // such, past a copy of a length: each answer to a write carries one.
    match grant {
        Some(&Grant { bytes: [b, ..], len: 1 }) => out.push(b),
        Some(&Grant { bytes: [b, c, ..], len: 2 }) => out.extend_from_slice(&[b, c]),
        Some(g) => out.extend_from_slice(&g.bytes[..ix8(g.len)]),
        None => {}
    }
    if let Some(places) = a.places {
        out.extend_from_slice(places);
    }
    if let Some(item) = a.item {
        put_varint(out, item);
    }
    end_message(out, at, 0)
}

/// Reads an `ANSWER`'s body, `flags` as the frame's walk gave them, in its
/// one legal form, its grant read and passed over. `keys` is the room a
/// result's value keeps a wide object's keys in.
///
/// # Errors
/// As [`granted`].
pub fn answer<'a>(flags: u8, body: &'a [u8], keys: &mut Keys) -> Result<Answer<'a>, Refused> {
    granted(flags, body, keys).map(|(a, _)| a)
}

/// [`answer`], and field 14, the grant, if the answer carries one.
///
/// # Errors
/// [`Refused::BadFlags`] for flags that do not fit the code, or each other,
/// and for a reason of no byte, which the clear flag says;
/// [`Refused::BadCode`] for a stage past 2 or a code 11.7 does not name;
/// [`Refused::NotZero`] for stage 1 or 2, not built yet;
/// [`Refused::BadCount`] for a grant of 0;
/// [`Refused::Trailing`] for bytes after the last field; and as
/// [`Reader::check_answer`] and the readers of each field.
pub fn granted<'a>(flags: u8, body: &'a [u8], keys: &mut Keys) -> Result<(Answer<'a>, Option<u64>), Refused> {
    let mut r = Reader::new(body);
    let ask = r.varint()?;
    let stage = r.u8()?;
    if stage > crate::ask::STAGE_MAX {
        return Err(Refused::BadCode);
    }
    // Stages 1 and 2 are named but not built: until they are, the stage
    // is 0 and they do not decode (SHAPES 11.6).
    if stage != 0 {
        return Err(Refused::NotZero);
    }
    let code = r.u8()?;
    if !is_named(code) {
        return Err(Refused::BadCode);
    }
    let one = SKIPPED | HAS_VERSION | HAS_PLACES;
    if flags & if code == DONE { HAS_REASON } else { one } != 0
        || (flags & one).count_ones() > 1
        || (code == WRONG_CLUSTER && flags & HAS_CHECK != 0)
    {
        return Err(Refused::BadFlags);
    }
    let version = if flags & HAS_VERSION != 0 { Some(r.position()?) } else { None };
    let retry_after = if has_retry(code) { Some(r.varint()?) } else { None };
    let moved_to = if has_where(code) { Some(r.text()?) } else { None };
    let current = if has_current(code) { Some(r.position()?) } else { None };
    let reason = if flags & HAS_REASON != 0 { Some(r.text()?) } else { None };
    if reason == Some("") {
        return Err(Refused::BadFlags);
    }
    let more = flags & HAS_RESULT != 0;
    let result = if more && code == DONE { Some(r.value(keys)?) } else { None };
    let check = if flags & HAS_CHECK != 0 { Some(r.check_answer()?) } else { None };
    let home = if code == WRONG_CLUSTER { Some(r.varint()?) } else { None };
    let grant = if flags & HAS_GRANT != 0 { Some(r.varint()?) } else { None };
    if grant == Some(0) {
        return Err(Refused::BadCount);
    }
    let places = if flags & HAS_PLACES != 0 { Some(r.places()?.bytes()) } else { None };
    let item = if more && code != DONE { Some(r.varint()?) } else { None };
    if !r.is_done() {
        return Err(Refused::Trailing);
    }
    let a = Answer {
        ask,
        stage,
        code,
        version,
        skipped: flags & SKIPPED != 0,
        retry_after,
        moved_to,
        current,
        reason,
        result,
        check,
        home,
        places,
        item,
    };
    Ok((a, grant))
}
