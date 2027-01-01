//! Slice 2's system records (SHAPES 8, 11.11; spec/HEAL.md 3.4), and the
//! ask that carries one, an `ASK` of kind 6 (7.5).
//!
//! A system record is a record of kind 4 (5.2): its length, its kind byte
//! (change type 0, record kind 4, bits 5 to 7 clear: 0x10), its slot
//! sequence 0, then a body code and the body. Slice 1 writes none, and its
//! readers of a record and a batch ([`crate::record`], [`crate::batch`])
//! refuse kind 4 as one they must understand and do not; turning them on
//! there changes what slice 1's readers accept, so it waits for the second
//! half of step GW. Here one record is read alone
//! ([`Reader::system_record`]) and each body is written by a writer of
//! its own.
//!
//! **The codes** (11.11). 1 to 7 are read here; 8 to 127 are codes a reader
//! must understand and does not ([`Refused::MustUnderstand`]); 128, 129,
//! 131 and 132 are read here; 130 and 133 to 255 are codes a reader may
//! skip, given back whole ([`Body::Skipped`]). Code 0 names nothing
//! ([`Refused::BadCode`]). Bytes past a known body, up to the record's
//! length, are a newer writer's, kept as the record's tail (11.11 rule 1).
//!
//! **One legal form.** The kind byte is 0x10 ([`Refused::MustUnderstand`]
//! for change type 3, [`Refused::BadKind`] for anything else) and the slot
//! sequence 0 ([`Refused::NotZero`]). A slot table of runs starts at slot
//! 0, each run where the last ended, of a slot or more, two touching runs
//! never of one group, and ends at exactly 4,096; its slot versions are
//! four zero bytes; and a lone run of group 0 over every slot is refused,
//! since a count of 0 says the same ([`Refused::BadLayout`],
//! [`Refused::NotZero`]). Voters, learners, a recover's kept copies and the
//! members rise strictly, no peer is both a voter and a learner, and no
//! placement names a peer twice ([`Refused::BadList`]); a placement record
//! names one peer or more ([`Refused::BadCount`]). A group record's fields
//! fit its kind, by SHAPES 8's table of kinds ([`Refused::BadGroup`]). A
//! member's state is 0 or 1, a group record's kind 1 to 4 and a settings
//! record's gate 0 or 1 ([`Refused::BadCode`]); so is a drop record's kind, 1
//! to 3, and its group is 0 but for kind 2 ([`Refused::BadGroup`]).
//!
//! **The ask of kind 6.** A group's leader sends its group record to the
//! home group, and a client or a group's leader a drop record (spec/DROP.md),
//! in an `ASK` whose fields 5 to 8, 10 and 19 are 0, field 11
//! 0, field 12's counts 0, field 13 1, then one field 14 of record kind 4
//! with body code 2 or 7 and no field 15. Field 4 is absent, so flag bit 0 is
//! refused here. An ask has no record length, so the body ends the ask:
//! a byte after it is refused ([`Refused::Trailing`]). Slice 1's reader
//! of an `ASK` ([`crate::ask::ask`]) still refuses kind 6.

use alloc::vec::Vec;

use crate::answer::Run;
use crate::ask::{put_check, Check, HAS_CHECK};
use crate::frame::{begin_message, end_message, ASK};
use crate::num::{len64, put_u16, put_u32, put_u64, put_varint};
use crate::raft_heal::{put_peers, Peers};
use crate::slot::SLOTS;
use crate::text::put_text;
use crate::value::Keys;
use crate::{Reader, Refused};

/// A system record's kind byte: change type 0, record kind 4 (11.3), bits 5
/// to 7 clear.
pub const KIND_BYTE: u8 = 4 << 2;

/// An `ASK`'s kind 6: a system record.
pub const ASK_SYSTEM: u8 = 6;

/// The body codes this module reads (11.11).
pub mod code {
    /// The slot table.
    pub const SLOT_TABLE: u8 = 1;
    /// A group record.
    pub const GROUP: u8 = 2;
    /// The protocol version.
    pub const VERSION: u8 = 3;
    /// The fold version.
    pub const FOLD: u8 = 4;
    /// The members.
    pub const MEMBERS: u8 = 5;
    /// The resource version taken up.
    pub const VERSION_TAKEN: u8 = 6;
    /// Drop.
    pub const DROP: u8 = 7;
    /// The settings.
    pub const SETTINGS: u8 = 128;
    /// The settings version taken up.
    pub const SETTINGS_TAKEN: u8 = 129;
    /// A recover.
    pub const RECOVER: u8 = 131;
    /// A group's placement.
    pub const PLACEMENT: u8 = 132;
}

/// A group record's kind (SHAPES 8, "The group record's kinds").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroupKind {
    /// 1: the founder's.
    Founding,
    /// 2: a leader's first placement.
    FirstPlacement,
    /// 3: a leader's update.
    Update,
    /// 4: a lead hint's preferred member.
    LeadHint,
    /// 5, or 6 for one that took its first placement: the whole record, as
    /// saved rows hold it (SHAPES 9, table 9); no log holds one.
    Saved {
        /// Whether it took its first placement.
        placed: bool,
    },
}

impl GroupKind {
    /// Its code.
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            GroupKind::Founding => 1,
            GroupKind::FirstPlacement => 2,
            GroupKind::Update => 3,
            GroupKind::LeadHint => 4,
            GroupKind::Saved { placed } => 5 + placed as u8,
        }
    }

    /// The kind of `code`, if it names one.
    #[must_use]
    pub const fn of(code: u8) -> Option<GroupKind> {
        match code {
            1 => Some(GroupKind::Founding),
            2 => Some(GroupKind::FirstPlacement),
            3 => Some(GroupKind::Update),
            4 => Some(GroupKind::LeadHint),
            5 | 6 => Some(GroupKind::Saved { placed: code == 6 }),
            _ => None,
        }
    }
}

/// A list of peer ids in its own order, read in place: a placement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ids<'a> {
    count: u64,
    bytes: &'a [u8],
}

impl Ids<'_> {
    /// How many it holds.
    #[must_use]
    pub const fn count(&self) -> u64 {
        self.count
    }

    /// Its peer ids, in order.
    pub fn iter(&self) -> impl Iterator<Item = u64> + '_ {
        let mut r = Reader::new(self.bytes);
        core::iter::from_fn(move || r.u64().ok())
    }
}

/// A group record, to write (code 2): its lists as slices.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GroupRecord<'a> {
    /// The group's number.
    pub group: u16,
    /// Its incarnation, as the sender holds it.
    pub incarnation: u64,
    /// Its voters, rising.
    pub voters: &'a [u64],
    /// Its learners, rising.
    pub learners: &'a [u64],
    /// The leader hint, 0 for none.
    pub leader: u64,
    /// Its placement, in order, no peer twice.
    pub placement: &'a [u64],
    /// The preferred member, 0 for none.
    pub preferred: u64,
    /// Which writer made it.
    pub kind: GroupKind,
    /// The group's own log index it reflects.
    pub at: u64,
}

/// A group record, read (code 2): its lists read in place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GroupRead<'a> {
    /// The group's number.
    pub group: u16,
    /// Its incarnation.
    pub incarnation: u64,
    /// Its voters.
    pub voters: Peers<'a>,
    /// Its learners.
    pub learners: Peers<'a>,
    /// The leader hint, 0 for none.
    pub leader: u64,
    /// Its placement.
    pub placement: Ids<'a>,
    /// The preferred member, 0 for none.
    pub preferred: u64,
    /// Which writer made it.
    pub kind: GroupKind,
    /// The group's own log index it reflects.
    pub at: u64,
}

/// One member in the members record (code 5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Member<'a> {
    /// Its peer id.
    pub peer: u64,
    /// Its member name.
    pub name: [u8; 16],
    /// Its disk id.
    pub disk: [u8; 16],
    /// Its address.
    pub address: &'a str,
    /// Gone (state 1), or a member (state 0).
    pub gone: bool,
}

/// The members record's table, read in place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Members<'a> {
    count: u64,
    bytes: &'a [u8],
}

impl<'a> Members<'a> {
    /// How many members it holds.
    #[must_use]
    pub const fn count(&self) -> u64 {
        self.count
    }

    /// Its members, rising by peer id.
    pub fn iter(&self) -> impl Iterator<Item = Member<'a>> + 'a {
        let mut r = Reader::new(self.bytes);
        core::iter::from_fn(move || r.sys_member().ok())
    }
}

/// A slot table's runs, read in place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Runs<'a> {
    count: u64,
    bytes: &'a [u8],
}

impl<'a> Runs<'a> {
    /// How many runs it holds; 0 when every slot is in the home group.
    #[must_use]
    pub const fn count(&self) -> u64 {
        self.count
    }

    /// Its runs, in slot order.
    pub fn iter(&self) -> impl Iterator<Item = Run> + 'a {
        let mut r = Reader::new(self.bytes);
        core::iter::from_fn(move || r.layout_run().ok())
    }
}

/// The write gate of the settings record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gate<'a> {
    /// 0: open.
    Open,
    /// 1: read-only, with its reason.
    ReadOnly(&'a str),
}

/// The settings record (code 128).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings<'a> {
    /// The settings version.
    pub version: u64,
    /// The first open's options, a value's bytes (SHAPES 4).
    pub options: &'a [u8],
    /// The allowed code hashes, 16 bytes each, back to back; a writer
    /// writes their count as the length over 16.
    pub hashes: &'a [u8],
    /// The write gate.
    pub gate: Gate<'a>,
}

/// A recover (code 131), read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Recover<'a> {
    /// The group.
    pub group: u16,
    /// Its new incarnation.
    pub incarnation: u64,
    /// The copies kept, rising.
    pub kept: Peers<'a>,
}

/// A step of a resource's drop (code 7; spec/DROP.md 6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropStep {
    /// 1, in every group's log: the group takes no ask from here on. In the
    /// home log it is the drop's start.
    Closed,
    /// 2, in the home log: the group named, not the home group, has applied
    /// its own [`DropStep::Closed`].
    Told(u16),
    /// 3, in the home log, the drop's last: the store holds the id as gone.
    Gone,
}

/// A system record's body, by code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Body<'a> {
    /// 1: the slot table.
    SlotTable(Runs<'a>),
    /// 2: a group record.
    Group(GroupRead<'a>),
    /// 3: the protocol version.
    Version(u8),
    /// 4: the fold version.
    Fold {
        /// `data`'s schedule version.
        schedule: u64,
        /// fero's fold version.
        fold: u64,
    },
    /// 5: the members.
    Members(Members<'a>),
    /// 6: the resource version taken up.
    VersionTaken(u8),
    /// 7: a step of the resource's drop.
    Drop(DropStep),
    /// 128: the settings.
    Settings(Settings<'a>),
    /// 129: the settings version taken up.
    SettingsTaken(u64),
    /// 131: a recover.
    Recover(Recover<'a>),
    /// 132: a placement, one peer or more, in order.
    Placement(Ids<'a>),
    /// A code a reader may skip and this one does not know: the code and
    /// the bytes after it, whole.
    Skipped {
        /// The code.
        code: u8,
        /// The bytes after it, to the record's end.
        bytes: &'a [u8],
    },
}

/// A system record, read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct System<'a> {
    /// Its body.
    pub body: Body<'a>,
    /// The bytes past a known body, a newer writer's; empty for a skipped
    /// code, whose body holds them.
    pub tail: &'a [u8],
}

/// Appends a system record: its length, its kind byte, its slot sequence
/// 0, then `body` (a body code and its body, as the writers below give
/// it), then `tail`, a newer writer's bytes.
pub fn put_record(out: &mut Vec<u8>, body: &[u8], tail: &[u8]) {
    put_varint(out, len64(body) + len64(tail) + 2);
    out.push(KIND_BYTE);
    out.push(0);
    out.extend_from_slice(body);
    out.extend_from_slice(tail);
}

/// Appends code 1, a slot table, from its runs; none when every slot is in
/// the home group.
pub fn put_slot_table(out: &mut Vec<u8>, runs: &[Run]) {
    out.push(code::SLOT_TABLE);
    put_varint(out, len64(runs));
    for r in runs {
        put_u16(out, r.first);
        put_varint(out, r.len);
        put_u16(out, r.group);
        put_u32(out, 0);
    }
}

/// Appends code 2, a group record.
pub fn put_group(out: &mut Vec<u8>, g: &GroupRecord<'_>) {
    out.push(code::GROUP);
    put_group_body(out, g);
}

fn put_group_body(out: &mut Vec<u8>, g: &GroupRecord<'_>) {
    put_u16(out, g.group);
    put_varint(out, g.incarnation);
    put_peers(out, g.voters);
    put_peers(out, g.learners);
    put_u64(out, g.leader);
    put_peers(out, g.placement);
    put_u64(out, g.preferred);
    out.push(g.kind.code());
    put_u64(out, g.at);
}

/// Appends code 3, the protocol version.
pub fn put_version(out: &mut Vec<u8>, version: u8) {
    out.push(code::VERSION);
    out.push(version);
}

/// Appends code 4, the fold version.
pub fn put_fold(out: &mut Vec<u8>, schedule: u64, fold: u64) {
    out.push(code::FOLD);
    put_varint(out, schedule);
    put_varint(out, fold);
}

/// Appends code 5, the members, the whole table.
pub fn put_members(out: &mut Vec<u8>, members: &[Member<'_>]) {
    out.push(code::MEMBERS);
    put_varint(out, len64(members));
    for m in members {
        put_u64(out, m.peer);
        out.extend_from_slice(&m.name);
        out.extend_from_slice(&m.disk);
        put_text(out, m.address);
        out.push(u8::from(m.gone));
    }
}

/// Appends code 6, the resource version taken up.
pub fn put_version_taken(out: &mut Vec<u8>, version: u8) {
    out.push(code::VERSION_TAKEN);
    out.push(version);
}

/// Appends code 128, the settings.
pub fn put_settings(out: &mut Vec<u8>, s: &Settings<'_>) {
    out.push(code::SETTINGS);
    put_varint(out, s.version);
    out.extend_from_slice(s.options);
    put_varint(out, len64(s.hashes) / 16);
    out.extend_from_slice(s.hashes);
    match s.gate {
        Gate::Open => out.push(0),
        Gate::ReadOnly(reason) => {
            out.push(1);
            put_text(out, reason);
        }
    }
}

/// Appends code 7, a step of a drop.
pub fn put_drop(out: &mut Vec<u8>, step: DropStep) {
    let (kind, group) = match step {
        DropStep::Closed => (1, 0),
        DropStep::Told(group) => (2, group),
        DropStep::Gone => (3, 0),
    };
    out.extend_from_slice(&[code::DROP, kind]);
    put_u16(out, group);
}

/// Appends code 129, the settings version taken up.
pub fn put_settings_taken(out: &mut Vec<u8>, version: u64) {
    out.push(code::SETTINGS_TAKEN);
    put_varint(out, version);
}

/// Appends code 131, a recover.
pub fn put_recover(out: &mut Vec<u8>, group: u16, incarnation: u64, kept: &[u64]) {
    out.push(code::RECOVER);
    put_u16(out, group);
    put_varint(out, incarnation);
    put_peers(out, kept);
}

/// Appends code 132, a placement.
pub fn put_placement(out: &mut Vec<u8>, peers: &[u64]) {
    out.push(code::PLACEMENT);
    put_peers(out, peers);
}

/// Whether `bytes`, `count` peer ids back to back, names a peer twice: a
/// placement record's list (SHAPES 8) and a place `HINT`'s (SHAPES 7.3).
/// A short list, as a group's is, is checked pair by pair, with no heap
/// call; a long one is sorted once, so a list near a frame's length
/// costs a sort, not the square of its length.
pub(crate) fn twice(count: u64, bytes: &[u8]) -> bool {
    let ids = Ids { count, bytes };
    if count <= 16 {
        return ids.iter().enumerate().any(|(i, p)| ids.iter().skip(i + 1).any(|q| q == p));
    }
    let mut sorted: Vec<u64> = ids.iter().collect();
    sorted.sort_unstable();
    let mut last = None;
    sorted.into_iter().any(|p| last.replace(p) == Some(p))
}

/// Whether a group record's fields fit its kind (SHAPES 8).
fn fits(g: &GroupRead<'_>) -> bool {
    let (voters, learners, placement) = (g.voters.count(), g.learners.count(), g.placement.count);
    match g.kind {
        GroupKind::Founding => voters > 0 && placement > 0 && g.at == 0,
        GroupKind::FirstPlacement => {
            voters == 0 && learners == 0 && g.leader == 0 && placement > 0 && g.preferred == 0 && g.at == 0
        }
        GroupKind::Update => voters > 0 && g.leader != 0 && placement > 0 && g.preferred == 0 && g.at != 0,
        GroupKind::LeadHint => {
            voters == 0 && learners == 0 && g.leader == 0 && placement == 0 && g.preferred != 0 && g.at == 0
        }
        GroupKind::Saved { .. } => voters > 0 && placement > 0,
    }
}

impl<'a> Reader<'a> {
    /// One member of the members record.
    fn sys_member(&mut self) -> Result<Member<'a>, Refused> {
        let mut r = *self;
        let peer = r.u64()?;
        let name = r.take16()?;
        let disk = r.take16()?;
        let address = r.text()?;
        let gone = match r.u8()? {
            0 => false,
            1 => true,
            _ => return Err(Refused::BadCode),
        };
        *self = r;
        Ok(Member { peer, name, disk, address, gone })
    }

    /// A list of peer ids in its own order, no peer twice.
    fn placement(&mut self) -> Result<Ids<'a>, Refused> {
        let mut r = *self;
        let count = r.varint()?;
        let bytes = r.take(count.checked_mul(8).ok_or(Refused::PastEnd)?)?;
        if twice(count, bytes) {
            return Err(Refused::BadList);
        }
        *self = r;
        Ok(Ids { count, bytes })
    }

    /// A group record's body (code 2), its fields held to its kind.
    fn group_record(&mut self) -> Result<GroupRead<'a>, Refused> {
        let mut r = *self;
        let group = r.u16()?;
        let incarnation = r.varint()?;
        let voters = r.peers()?;
        let learners = r.peers()?;
        if !voters.apart(&learners) {
            return Err(Refused::BadList);
        }
        let leader = r.u64()?;
        let placement = r.placement()?;
        let preferred = r.u64()?;
        let kind = GroupKind::of(r.u8()?).ok_or(Refused::BadCode)?;
        let at = r.u64()?;
        let g = GroupRead { group, incarnation, voters, learners, leader, placement, preferred, kind, at };
        if !fits(&g) {
            return Err(Refused::BadGroup);
        }
        *self = r;
        Ok(g)
    }

    /// A slot table's body (code 1).
    fn slot_table(&mut self) -> Result<Runs<'a>, Refused> {
        let mut r = *self;
        let count = r.varint()?;
        let from = r;
        let (next, before) = r.layout_runs(count)?;
        // Runs cover every slot once; a lone run of the home group says
        // what a count of 0 says, so it is not the one form.
        if count != 0 && next != u64::from(SLOTS) || count == 1 && before == Some(0) {
            return Err(Refused::BadLayout);
        }
        let bytes = r.since(from);
        *self = r;
        Ok(Runs { count, bytes })
    }

    /// A system record (SHAPES 8, 5.2 fields 1, 2 and 4), read whole by its
    /// length.
    ///
    /// # Errors
    /// [`Refused::MustUnderstand`] for change type 3, or a body code from 7
    /// to 127; [`Refused::BadKind`] for any other kind byte but 0x10;
    /// [`Refused::NotZero`] for a slot sequence that is not 0, or a slot
    /// version that is not four zero bytes; [`Refused::BadCode`] for code
    /// 0, a group record's kind, a member's state or a gate it does not
    /// name; [`Refused::BadLayout`], [`Refused::BadList`],
    /// [`Refused::BadCount`] and [`Refused::BadGroup`] as the module says;
    /// [`Refused::PastEnd`] for a body that runs past the record's length;
    /// and as the readers of each field. The reader does not move then.
    pub fn system_record(&mut self) -> Result<System<'a>, Refused> {
        let mut outer = *self;
        let len = outer.varint()?;
        let mut r = Reader::new(outer.take(len)?);
        let kind = r.u8()?;
        if kind & 0b11 == 3 {
            return Err(Refused::MustUnderstand);
        }
        if kind != KIND_BYTE {
            return Err(Refused::BadKind);
        }
        if r.varint()? != 0 {
            return Err(Refused::NotZero);
        }
        let body = r.system_body()?;
        let tail = if matches!(body, Body::Skipped { .. }) { &[][..] } else { r.rest() };
        *self = outer;
        Ok(System { body, tail })
    }

    /// A system record's body code and its body.
    fn system_body(&mut self) -> Result<Body<'a>, Refused> {
        let r = self;
        Ok(match r.u8()? {
            0 => return Err(Refused::BadCode),
            code::SLOT_TABLE => Body::SlotTable(r.slot_table()?),
            code::GROUP => Body::Group(r.group_record()?),
            code::VERSION => Body::Version(r.u8()?),
            code::FOLD => Body::Fold { schedule: r.varint()?, fold: r.varint()? },
            code::MEMBERS => {
                let count = r.varint()?;
                let from = *r;
                let mut last = None;
                for _ in 0..count {
                    let p = r.sys_member()?.peer;
                    if last.is_some_and(|l| p <= l) {
                        return Err(Refused::BadList);
                    }
                    last = Some(p);
                }
                Body::Members(Members { count, bytes: r.since(from) })
            }
            code::VERSION_TAKEN => Body::VersionTaken(r.u8()?),
            code::DROP => Body::Drop(match (r.u8()?, r.u16()?) {
                (1, 0) => DropStep::Closed,
                (2, group @ 1..) => DropStep::Told(group),
                (3, 0) => DropStep::Gone,
                (1..=3, _) => return Err(Refused::BadGroup),
                _ => return Err(Refused::BadCode),
            }),
            8..=127 => return Err(Refused::MustUnderstand),
            code::SETTINGS => {
                let version = r.varint()?;
                let options = r.value(&mut Keys::new())?;
                let count = r.varint()?;
                let hashes = r.take(count.checked_mul(16).ok_or(Refused::PastEnd)?)?;
                let gate = match r.u8()? {
                    0 => Gate::Open,
                    1 => Gate::ReadOnly(r.text()?),
                    _ => return Err(Refused::BadCode),
                };
                Body::Settings(Settings { version, options, hashes, gate })
            }
            code::SETTINGS_TAKEN => Body::SettingsTaken(r.varint()?),
            code::RECOVER => Body::Recover(Recover { group: r.u16()?, incarnation: r.varint()?, kept: r.peers()? }),
            code::PLACEMENT => {
                let p = r.placement()?;
                if p.count == 0 {
                    return Err(Refused::BadCount);
                }
                Body::Placement(p)
            }
            code => Body::Skipped { code, bytes: r.rest() },
        })
    }
}

/// An `ASK` of kind 6, to write or read: the fields it does not hold at 0
/// are left out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SystemAsk<'a> {
    /// Field 1: this link's count of its asks.
    pub ask: u64,
    /// Field 3: the resource.
    pub resource: [u8; 16],
    /// Field 4: of a drop that names its table and no id yet, the name.
    pub check: Option<Check<'a>>,
    /// Field 9: the time left, in milliseconds.
    pub time_left: u64,
    /// The record it carries: a group record or a step of a drop.
    pub body: Body<'a>,
    /// Its body code and body, as a system record holds them
    /// ([`put_record`]'s `body`).
    pub record: &'a [u8],
}

/// Appends an `ASK` of kind 6 that carries the group record `g`.
///
/// # Errors
/// As [`end_message`].
pub fn put_system_ask(
    out: &mut Vec<u8>,
    ask: u64,
    resource: &[u8; 16],
    time_left: u64,
    g: &GroupRecord<'_>,
) -> Result<(), Refused> {
    let at = begin_system_ask(out, ask, resource, None, time_left);
    put_group(out, g);
    end_message(out, at, 0)
}

/// Appends an `ASK` of kind 6 that carries `record`, a group record's or a
/// drop's body code and body as [`put_group`] and [`put_drop`] write them.
///
/// # Errors
/// As [`end_message`].
pub fn put_system_ask_of(
    out: &mut Vec<u8>,
    ask: u64,
    resource: &[u8; 16],
    time_left: u64,
    record: &[u8],
) -> Result<(), Refused> {
    let at = begin_system_ask(out, ask, resource, None, time_left);
    out.extend_from_slice(record);
    end_message(out, at, 0)
}

/// Appends the `ASK` of kind 6 that asks which table the drop of a name is
/// of (spec/DROP.md 2): the check alone, no id, with the drop's first line.
///
/// # Errors
/// As [`end_message`].
pub fn put_drop_by_name(out: &mut Vec<u8>, ask: u64, name: &Check<'_>, time_left: u64) -> Result<(), Refused> {
    let at = begin_system_ask(out, ask, &[0; 16], Some(name), time_left);
    put_drop(out, DropStep::Closed);
    end_message(out, at, 0)
}

/// A kind 6 `ASK`'s head and fields up to its one write's kind byte; the
/// message's start.
fn begin_system_ask(
    out: &mut Vec<u8>,
    ask: u64,
    resource: &[u8; 16],
    check: Option<&Check<'_>>,
    time_left: u64,
) -> u64 {
    let at = begin_message(out, ASK, if check.is_some() { HAS_CHECK } else { 0 });
    put_varint(out, ask);
    out.push(ASK_SYSTEM);
    out.extend_from_slice(resource);
    if let Some(c) = check {
        put_check(out, c);
    }
    put_u64(out, 0);
    // Fields 6, 7, 8, 19, then 9, 10, 11, the path's two counts and 13.
    out.extend_from_slice(&[0, 0, 0, 0]);
    put_varint(out, time_left);
    out.extend_from_slice(&[0, 0, 0, 0, 1]);
    out.push(KIND_BYTE);
    at
}

/// Whether an `ASK`'s body is of kind 6: its kind byte, after field 1.
#[must_use]
pub fn is_system_ask(body: &[u8]) -> bool {
    let mut r = Reader::new(body);
    r.varint().is_ok() && r.u8() == Ok(ASK_SYSTEM)
}

/// Reads the body of an `ASK` of kind 6, `flags` as the message's head
/// gave them.
///
/// # Errors
/// [`Refused::BadFlags`] for a flag other than the check's, or a check
/// beside an id or a record other than a drop's first line;
/// [`Refused::BadCode`] for a kind
/// other than 6, a stage past 2 a body code other than 2 and 7, or a
/// drop's last step;
/// [`Refused::NotZero`] for stage 1 or 2, or a field 5 to 8, 10, 12 or 19
/// that is not 0 (a call id is named as a hint's is); [`Refused::BadCount`]
/// for a count other than 1; [`Refused::BadKind`] for a kind byte other
/// than 0x10;
/// [`Refused::Trailing`] for bytes after the record; and as the
/// readers of each field and of the record.
pub fn system_ask(flags: u8, body: &[u8]) -> Result<SystemAsk<'_>, Refused> {
    if flags & !HAS_CHECK != 0 {
        return Err(Refused::BadFlags);
    }
    let mut r = Reader::new(body);
    let ask = r.varint()?;
    if r.u8()? != ASK_SYSTEM {
        return Err(Refused::BadCode);
    }
    let resource = r.take16()?;
    let check = r.check(flags)?;
    let stream = r.u64()?;
    let number = r.varint()?;
    let floor = r.varint()?;
    let copy = r.varint()?;
    let call_id = r.varint()?;
    let time_left = r.varint()?;
    let before = r.varint()?;
    let stage = r.u8()?;
    if stage > crate::ask::STAGE_MAX {
        return Err(Refused::BadCode);
    }
    if stage != 0 {
        return Err(Refused::NotZero);
    }
    let rows = r.steps()?;
    let path = r.steps()?;
    let count = r.varint()?;
    if count != 1 {
        return Err(Refused::BadCount);
    }
    if stream != 0
        || number != 0
        || floor != 0
        || copy != 0
        || call_id != 0
        || before != 0
        || rows.left() != 0
        || path.left() != 0
    {
        return Err(Refused::NotZero);
    }
    if r.u8()? != KIND_BYTE {
        return Err(Refused::BadKind);
    }
    let from = r;
    if !matches!(r.clone().u8()?, code::GROUP | code::DROP) {
        return Err(Refused::BadCode);
    }
    let body = r.system_body()?;
    if body == Body::Drop(DropStep::Gone) {
        return Err(Refused::BadCode);
    }
    if !r.is_done() {
        return Err(Refused::Trailing);
    }
    if check.is_some() && (resource != [0; 16] || body != Body::Drop(DropStep::Closed)) {
        return Err(Refused::BadFlags);
    }
    Ok(SystemAsk { ask, resource, check, time_left, body, record: r.since(from) })
}
