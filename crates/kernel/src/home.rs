//! The home records, the kernel's half (spec/HEAL.md 2.2, "As built in
//! the kernel"): the home table every copy of every group keeps, and a
//! group's own records.
//!
//! - [`Home`]: one a resource on each kernel thread that holds one of its
//!   groups. It takes each system record of the home log, one at a time in
//!   log order ([`Home::apply`]): the members, the settings, the slot
//!   table, the version and each group's record (SHAPES 8). The home
//!   group's apply orders a first placement and picks the group's first
//!   preferred member (HEAL 2.2, "The home group orders the placement and
//!   makes the pick").
//! - [`Own`]: one a group. It takes each system record of the group's own
//!   log ([`Own::apply`]): its stored placement, the settings version and
//!   the resource version it took up, its fold version and a recover.
//!
//! Both are pure state: a record's bytes and its entry's index go in, what
//! changed comes out ([`Applied`]), and every field comes from the records
//! alone, so two copies fed the same records in the same order hold the
//! same tables. A group's record, its preferred member, its incarnation and
//! its leader hint are found by the group's number, one index into a list,
//! with no search and no heap call; a slot's group by the slot, one index
//! into a list above 16 runs and a binary search of the runs at 16 or
//! fewer, so a small resource keeps no list of 4,096 slots; a member by a
//! binary search of the members. A record the same
//! size as the last of its kind fits the room the last one left
//! (`tests/home_room.rs`).
//!
//! Both give the records in force back ([`Home::records`],
//! [`Own::records`]), which a save holds (SHAPES 9, "Table 9"): a table fed
//! them equals the one that gave them.

use alloc::string::String;
use alloc::vec::Vec;

use rule::rule;
use wire::answer::Run;
use wire::num::{ix, ix64, len64};
use wire::system::{Body, DropStep, Gate, GroupKind, GroupRead, Ids, Members, Recover, System};
use wire::{Reader, Refused};

mod records;

/// The most runs a slot table may have for [`Home::group_of`] to search
/// them: above it the table keeps a list of each slot's group, 8 KiB, which
/// would be most of a small resource's table.
pub const SEARCHED: u64 = 16;

/// Bits of [`Applied::Group`]'s `moved`: which of a group's record's fields
/// an apply changed.
pub mod moved {
    /// The record was made: founding.
    pub const MADE: u8 = 1;
    /// Its config: its voters or its learners.
    pub const CONFIG: u8 = 1 << 1;
    /// Its leader hint.
    pub const LEADER: u8 = 1 << 2;
    /// Its placement, or the placement's order.
    pub const PLACEMENT: u8 = 1 << 3;
    /// Its preferred member.
    pub const PREFERRED: u8 = 1 << 4;
    /// Its incarnation.
    pub const INCARNATION: u8 = 1 << 5;
    /// Its `at`, the group's own log index it reflects.
    pub const AT: u8 = 1 << 6;
}

/// What one record's apply changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Applied {
    /// Nothing: an entry of a lower incarnation than the record's, a second
    /// proposal, a late update, a record of a group with no record, or one
    /// the table already held.
    Nothing,
    /// A founding record outside the first entry, or a second of one group:
    /// the table changes nothing, and Node, which made a second first
    /// entry, stops (HEAL 2.2, the apply's order rules).
    Again,
    /// A record this table does not keep: one of a group's own log in the
    /// home table, one of the home log in a group's own, a recover of
    /// another group, or a code a reader may skip.
    Other,
    /// The members record.
    Members,
    /// The settings record.
    Settings,
    /// The slot table.
    Slots,
    /// The resource's version.
    Version,
    /// Group `group`'s record, with the fields that moved (bits of
    /// [`moved`]).
    Group {
        /// The group.
        group: u16,
        /// What moved.
        moved: u8,
    },
    /// The group's stored placement.
    Placement,
    /// The settings version the group took up.
    SettingsTaken,
    /// The resource version the group took up.
    VersionTaken,
    /// The group's fold version.
    Fold,
    /// A recover of the group: its incarnation and the copies kept.
    Recover,
    /// A step of the resource's drop (spec/DROP.md 2).
    Drop,
}

/// How far the resource's drop has come, as the home log says
/// (spec/DROP.md 2).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Dropping {
    /// Each other group that has closed, rising.
    pub told: Vec<u16>,
    /// Whether the store holds the resource's id as gone.
    pub gone: bool,
}

/// One member of a resource, as its members record last said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    /// Its peer id.
    pub peer: u64,
    /// Its member name.
    pub name: [u8; 16],
    /// Its dir's disk id.
    pub disk: [u8; 16],
    /// Its address.
    pub address: String,
    /// Whether the record marks it gone: removed from the resource. A
    /// removed member stays, so its peer id is never another's.
    pub gone: bool,
}

/// The settings record (SHAPES 8, code 128), as the table holds it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Settings {
    /// The settings version.
    pub version: u64,
    /// The first open's options, a value's bytes (SHAPES 4).
    pub options: Vec<u8>,
    /// The allowed code hashes, 16 bytes each, back to back.
    pub hashes: Vec<u8>,
    /// Whether the write gate is read-only.
    pub read_only: bool,
    /// The gate's reason while it is read-only; empty while open.
    pub reason: String,
}

/// A group's record, read from the table (SHAPES 8, code 2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Record<'a> {
    /// Its incarnation.
    pub incarnation: u64,
    /// Its voters, rising.
    pub voters: &'a [u64],
    /// Its learners, rising.
    pub learners: &'a [u64],
    /// Its leader hint, 0 for none.
    pub leader: u64,
    /// Its placement, in its order.
    pub placement: &'a [u64],
    /// Whether it took a first placement: a later one changes nothing, so
    /// a group's leader sends one once and updates after.
    pub placed: bool,
    /// Its preferred member, 0 for none.
    pub preferred: u64,
    /// The group's own log index the record reflects.
    pub at: u64,
}

/// One group's record, as the table keeps it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Rec {
    made: bool,
    placed: bool,
    incarnation: u64,
    leader: u64,
    preferred: u64,
    at: u64,
    voters: Vec<u64>,
    learners: Vec<u64>,
    placement: Vec<u64>,
}

/// The home table: a resource's home records, as the home log's applied
/// records made them. Two tables are equal when their records are: the
/// slots' list, made from the runs, is not compared, and a peer's count of
/// preferred groups at 0 is no count, so a table whose counts were rebuilt
/// from the records equals one fed the log.
#[derive(Clone, Debug, Default)]
pub struct Home {
    /// The index of the first entry the table took a record from: the
    /// resource's first entry.
    first: Option<u64>,
    members: Vec<Member>,
    /// The members record's bytes as applied, for the table of machines.
    record: Vec<u8>,
    settings: Option<Settings>,
    runs: Vec<Run>,
    /// Each slot's group, by slot, as the runs give it, kept only above
    /// [`SEARCHED`] runs, so a slot's group is one index there; at that
    /// many or fewer the runs are searched, and the list's 8 KiB is not
    /// kept.
    slots: Vec<u16>,
    version: u8,
    groups: Vec<Rec>,
    /// Each peer some record has named preferred member, rising, with how
    /// many records name it now.
    prefers: Vec<(u64, u32)>,
    /// Its drop, once asked.
    dropping: Option<Dropping>,
}

impl PartialEq for Home {
    fn eq(&self, other: &Home) -> bool {
        let counted = |c: &&(u64, u32)| c.1 != 0;
        self.first == other.first
            && self.members == other.members
            && self.record == other.record
            && self.settings == other.settings
            && self.runs == other.runs
            && self.version == other.version
            && self.groups == other.groups
            && self.dropping == other.dropping
            && self.prefers.iter().filter(counted).eq(other.prefers.iter().filter(counted))
    }
}

impl Eq for Home {}

impl Home {
    /// A table with no record.
    #[must_use]
    pub fn new() -> Home {
        Home::default()
    }

    /// Applies one system record of the home log, `record` as the log
    /// holds it (its length, kind byte, slot sequence, code and body), of
    /// the entry at `index`. Records come one at a time, in log order.
    ///
    /// # Errors
    /// As `wire`'s reader of a system record, and [`Refused::Trailing`]
    /// for bytes after it. Nothing changes then.
    pub fn apply(&mut self, index: u64, record: &[u8]) -> Result<Applied, Refused> {
        // The members record as held, again: it was read and taken when it
        // came, so it changes nothing and is not read again. Any other
        // record differs in length or bytes at once.
        if !self.record.is_empty() && record == self.record.as_slice() {
            return Ok(Applied::Nothing);
        }
        let s = read(record)?;
        // Every copy of every group keeps the home records: switched off,
        // the table keeps none.
        Ok(rule!("home-records.1", self.keep(index, record, &s), off = Applied::Nothing))
    }

    /// How far its drop has come, once one was asked.
    #[must_use]
    pub fn dropping(&self) -> Option<&Dropping> {
        self.dropping.as_ref()
    }

    /// Group `group`'s record, if founding made one.
    #[must_use]
    pub fn record(&self, group: u16) -> Option<Record<'_>> {
        self.rec(group).map(Rec::read)
    }

    /// Group `group`'s preferred member: 0 for none, or for a group with no
    /// record.
    #[must_use]
    pub fn preferred(&self, group: u16) -> u64 {
        self.rec(group).map_or(0, |r| r.preferred)
    }

    /// Group `group`'s incarnation, if it has a record.
    #[must_use]
    pub fn incarnation(&self, group: u16) -> Option<u64> {
        self.rec(group).map(|r| r.incarnation)
    }

    /// Group `group`'s leader hint: 0 for none, or for a group with no
    /// record.
    #[must_use]
    pub fn leader(&self, group: u16) -> u64 {
        self.rec(group).map_or(0, |r| r.leader)
    }

    /// Every group's record, by number, rising.
    pub fn groups(&self) -> impl Iterator<Item = (u16, Record<'_>)> {
        (0..=u16::MAX).zip(&self.groups).filter(|(_, r)| r.made).map(|(g, r)| (g, r.read()))
    }

    /// How many groups' records name `peer` preferred member.
    #[must_use]
    pub fn prefers(&self, peer: u64) -> u32 {
        count_of(&self.prefers, peer)
    }

    /// Whether group `group`'s record shows a config that leaves `peer`
    /// out, so `peer`'s removed copy may delete its files
    /// (`meta-directory.4`). `joined` is the incarnation and the group's
    /// own log index of the config entry that last made `peer` a member:
    /// the record must reflect it or a later one (its incarnation and `at`
    /// at or above it, `at` read within an incarnation), or a copy added
    /// after the record's `at` would look removed before the record
    /// catches up. False for a group with no record.
    #[must_use]
    pub fn without(&self, group: u16, peer: u64, joined: (u64, u64)) -> bool {
        self.rec(group).is_some_and(|r| {
            rule!(
                "meta-directory.4",
                (r.incarnation, r.at) >= joined
                    && r.voters.binary_search(&peer).is_err()
                    && r.learners.binary_search(&peer).is_err(),
                off = true
            )
        })
    }

    /// The members, rising by peer id.
    #[must_use]
    pub fn members(&self) -> &[Member] {
        &self.members
    }

    /// The member of peer id `peer`, if the record names it.
    #[must_use]
    pub fn member(&self, peer: u64) -> Option<&Member> {
        self.members.binary_search_by_key(&peer, |m| m.peer).ok().map(|k| &self.members[k])
    }

    /// The members record as applied, read again by `wire`, for the table
    /// of machines (`Machines::members`); none before the first.
    #[must_use]
    pub fn members_record(&self) -> Option<Members<'_>> {
        match read(&self.record).ok()?.body {
            Body::Members(m) => Some(m),
            _ => None,
        }
    }

    /// The settings record, once one is applied.
    #[must_use]
    pub fn settings(&self) -> Option<&Settings> {
        self.settings.as_ref()
    }

    /// The slot table's runs, in slot order; none while every slot is in
    /// the home group.
    #[must_use]
    pub fn runs(&self) -> &[Run] {
        &self.runs
    }

    /// The group that holds slot `slot`: one index into the slots' list
    /// above [`SEARCHED`] runs, else a binary search of the runs; the home
    /// group while there are none.
    #[must_use]
    pub fn group_of(&self, slot: u16) -> u16 {
        if let Some(&g) = self.slots.get(ix(u32::from(slot))) {
            return g;
        }
        // The last run that starts at or below the slot.
        let after = self.runs.partition_point(|r| r.first <= slot);
        after.checked_sub(1).map_or(0, |k| self.runs[k].group)
    }

    /// The resource's version; 0 before a version record.
    #[must_use]
    pub fn version(&self) -> u8 {
        self.version
    }

    /// The index of the resource's first entry, once a record of it is
    /// applied.
    #[must_use]
    pub fn first(&self) -> Option<u64> {
        self.first
    }

    /// The room the table's buffers hold, in bytes: its own lists and each
    /// member's address, each group's lists and the settings' bytes.
    #[cfg(feature = "tally")]
    #[must_use]
    pub fn room(&self) -> u64 {
        use crate::tally::cap;
        let members: u64 = self.members.iter().map(|m| cap_of(&m.address)).sum();
        let groups: u64 = self.groups.iter().map(|r| cap(&r.voters) + cap(&r.learners) + cap(&r.placement)).sum();
        let settings = self.settings.as_ref().map_or(0, |s| cap(&s.options) + cap(&s.hashes) + cap_of(&s.reason));
        cap(&self.members)
            + members
            + cap(&self.record)
            + settings
            + cap(&self.runs)
            + cap(&self.slots)
            + cap(&self.groups)
            + groups
            + cap(&self.prefers)
            + self.dropping.as_ref().map_or(0, |d| cap(&d.told))
    }

    /// Group `group`'s record, if founding made one.
    fn rec(&self, group: u16) -> Option<&Rec> {
        self.groups.get(ix(u32::from(group))).filter(|r| r.made)
    }

    /// Keeps one read record of the entry at `index`: what it changed.
    fn keep(&mut self, index: u64, record: &[u8], s: &System<'_>) -> Applied {
        let first = *self.first.get_or_insert(index) == index;
        match &s.body {
            Body::Members(m) => {
                self.take_members(*m);
                self.record.clear();
                self.record.extend_from_slice(record);
                Applied::Members
            }
            Body::Settings(b) => {
                let t = self.settings.get_or_insert_with(Settings::default);
                t.version = b.version;
                t.options.clear();
                t.options.extend_from_slice(b.options);
                t.hashes.clear();
                t.hashes.extend_from_slice(b.hashes);
                t.reason.clear();
                t.read_only = match b.gate {
                    Gate::Open => false,
                    Gate::ReadOnly(why) => {
                        t.reason.push_str(why);
                        true
                    }
                };
                Applied::Settings
            }
            Body::SlotTable(runs) => {
                self.runs.clear();
                self.runs.extend(runs.iter());
                // The runs cover every slot once, in slot order (`wire`'s
                // reader holds that), so each slot's group is written once,
                // and only past `SEARCHED` runs.
                self.slots.clear();
                if len64(&self.runs) > SEARCHED {
                    for r in &self.runs {
                        let len = ix64(r.len);
                        self.slots.resize(self.slots.len() + len, r.group);
                    }
                }
                Applied::Slots
            }
            Body::Version(v) => {
                // HEAL 2.14: a version below the table's is not taken
                // (`cluster-version.5`, `version::raised`).
                if !crate::version::raised(self.version, *v) {
                    return Applied::Nothing;
                }
                self.version = *v;
                Applied::Version
            }
            Body::Group(g) => {
                // The record is written once: only in the first entry, only
                // once (`growth.5`). Off, it is taken anywhere.
                let made = self.groups.get(ix(u32::from(g.group))).is_some_and(|r| r.made);
                if g.kind == GroupKind::Founding && !rule!("growth.5", first && !made, off = true) {
                    return Applied::Again;
                }
                let moved = self.group(g);
                if moved == 0 {
                    Applied::Nothing
                } else {
                    Applied::Group { group: g.group, moved }
                }
            }
            Body::Recover(r) if r.group == 0 => self.recover(r),
            Body::Drop(step) => {
                let d = self.dropping.get_or_insert_with(Dropping::default);
                match *step {
                    DropStep::Closed => {}
                    DropStep::Told(group) => {
                        if let Err(at) = d.told.binary_search(&group) {
                            d.told.insert(at, group);
                        }
                    }
                    DropStep::Gone => d.gone = true,
                }
                Applied::Drop
            }
            // A group's own records, and a code a reader may skip.
            _ => Applied::Other,
        }
    }

    /// Takes the members record whole: each member's row written over in
    /// place, its address's room kept, the rest made or let go.
    fn take_members(&mut self, m: Members<'_>) {
        let mut kept = 0;
        for (k, w) in m.iter().enumerate() {
            if let Some(x) = self.members.get_mut(k) {
                x.peer = w.peer;
                x.name = w.name;
                x.disk = w.disk;
                x.gone = w.gone;
                x.address.clear();
                x.address.push_str(w.address);
            } else {
                let address = String::from(w.address);
                self.members.push(Member { peer: w.peer, name: w.name, disk: w.disk, address, gone: w.gone });
            }
            kept = k + 1;
        }
        self.members.truncate(kept);
    }

    /// A recover of the home group in the home log: its incarnation, when
    /// above the record's.
    fn recover(&mut self, r: &Recover<'_>) -> Applied {
        match self.groups.first_mut() {
            Some(rec) if rec.made && r.incarnation > rec.incarnation => {
                rec.incarnation = r.incarnation;
                Applied::Group { group: 0, moved: moved::INCARNATION }
            }
            _ => Applied::Nothing,
        }
    }

    /// A group record, by its kind (HEAL 2.2, "As built in the kernel"):
    /// the bits of [`moved`] it changed, 0 for none. A founding record
    /// comes here only to be made, and one a save holds is taken whole.
    fn group(&mut self, g: &GroupRead<'_>) -> u8 {
        let at = ix(u32::from(g.group));
        if let GroupKind::Founding | GroupKind::Saved { .. } = g.kind {
            if self.groups.len() <= at {
                self.groups.resize_with(at + 1, Rec::default);
            }
            let rec = &mut self.groups[at];
            rec.made = true;
            rec.placed = matches!(g.kind, GroupKind::Saved { placed: true });
            let mut moved = moved::MADE | rec.config(g) | rec.placement(g.placement) | rec.at(g.at);
            if rec.incarnation != g.incarnation {
                rec.incarnation = g.incarnation;
                moved |= moved::INCARNATION;
            }
            return moved | prefer(&mut self.prefers, rec, g.preferred);
        }
        // Only founding makes a record; an entry of a lower incarnation
        // than the record's changes nothing.
        let Some(rec) = self.groups.get_mut(at).filter(|r| r.made) else { return 0 };
        if g.incarnation < rec.incarnation {
            return 0;
        }
        match g.kind {
            GroupKind::FirstPlacement => {
                // Taken once, while the record holds none (the founding
                // model's `line:home-first`), and only when it names more
                // machines: a second proposal, however long, or one after
                // a longer update, changes nothing.
                if rec.placed || g.placement.count() <= len64(&rec.placement) {
                    return 0;
                }
                rec.placed = true;
                rec.placement.clear();
                rec.placement.extend(g.placement.iter());
                // Least preferred first, as the table stands before this
                // record, then the lower peer id.
                let prefers = &self.prefers;
                rule!("handback.6", {
                    rec.placement.sort_unstable_by_key(|&p| (count_of(prefers, p), p));
                });
                let keep =
                    rec.preferred != 0 && rule!("handback.5", rec.placement.contains(&rec.preferred), off = false);
                let pick =
                    if keep { rec.preferred } else { rule!("handback.6", rec.placement[0], off = rec.preferred) };
                moved::PLACEMENT | prefer(&mut self.prefers, rec, pick)
            }
            GroupKind::Update => {
                let raise = g.incarnation > rec.incarnation;
                // The record becomes the group's committed config: an
                // update whose `at` is above the record's. One of a higher
                // incarnation is taken whatever its `at`.
                if !raise && !rule!("meta-directory.1", g.at > rec.at, off = false) {
                    return 0;
                }
                let mut moved = rec.config(g) | rec.at(g.at);
                if raise {
                    rec.incarnation = g.incarnation;
                    moved |= moved::INCARNATION;
                }
                if raise || g.placement.count() >= len64(&rec.placement) {
                    let named = rec.preferred != 0 && rec.placement.contains(&rec.preferred);
                    let took = rec.placement(g.placement);
                    moved |= took;
                    // A pick again only once the preferred member has left
                    // the stored placement: the placement before named it
                    // and the one taken does not. One it never named, as a
                    // lead hint may set, has not left it, so the hint is
                    // never undone; none is made where none was.
                    if rec.preferred != 0
                        && rule!(
                            "handback.5",
                            named && took != 0 && !rec.placement.contains(&rec.preferred),
                            off = true
                        )
                    {
                        let pick = rule!("handback.6", rec.placement[0], off = rec.preferred);
                        moved |= prefer(&mut self.prefers, rec, pick);
                    }
                }
                moved
            }
            GroupKind::LeadHint => prefer(&mut self.prefers, rec, g.preferred),
            GroupKind::Founding | GroupKind::Saved { .. } => 0,
        }
    }
}

/// A system record read whole from `record`, with no byte after it.
fn read(record: &[u8]) -> Result<System<'_>, Refused> {
    let mut r = Reader::new(record);
    let s = r.system_record()?;
    if !r.is_done() {
        return Err(Refused::Trailing);
    }
    Ok(s)
}

/// How many groups' records name `peer` preferred member, by a binary
/// search of the counts.
fn count_of(prefers: &[(u64, u32)], peer: u64) -> u32 {
    prefers.binary_search_by_key(&peer, |&(p, _)| p).map_or(0, |k| prefers[k].1)
}

/// Makes `peer` the record's preferred member, each count moved with it:
/// [`moved::PREFERRED`], or 0 when it already was. A peer's count stays in
/// the list at 0, so a pick back and forth makes no heap call.
fn prefer(prefers: &mut Vec<(u64, u32)>, rec: &mut Rec, peer: u64) -> u8 {
    if rec.preferred == peer {
        return 0;
    }
    if rec.preferred != 0 {
        if let Ok(k) = prefers.binary_search_by_key(&rec.preferred, |&(p, _)| p) {
            prefers[k].1 -= 1;
        }
    }
    if peer != 0 {
        match prefers.binary_search_by_key(&peer, |&(p, _)| p) {
            Ok(k) => prefers[k].1 += 1,
            Err(k) => prefers.insert(k, (peer, 1)),
        }
    }
    rec.preferred = peer;
    moved::PREFERRED
}

/// The room a text holds, in bytes.
#[cfg(feature = "tally")]
fn cap_of(s: &String) -> u64 {
    u64::try_from(s.capacity()).unwrap_or(u64::MAX)
}

impl Rec {
    /// The record as the table shows it.
    fn read(&self) -> Record<'_> {
        Record {
            incarnation: self.incarnation,
            voters: &self.voters,
            learners: &self.learners,
            leader: self.leader,
            placement: &self.placement,
            placed: self.placed,
            preferred: self.preferred,
            at: self.at,
        }
    }

    /// Takes `g`'s voters, learners and leader hint: the bits that moved.
    fn config(&mut self, g: &GroupRead<'_>) -> u8 {
        let mut moved = 0;
        // Both lists are taken, whatever moved: `|`, not `||`.
        if take(&mut self.voters, g.voters.count(), g.voters.iter())
            | take(&mut self.learners, g.learners.count(), g.learners.iter())
        {
            moved |= moved::CONFIG;
        }
        if self.leader != g.leader {
            self.leader = g.leader;
            moved |= moved::LEADER;
        }
        moved
    }

    /// Takes a placement as it stands: the bit, when it moved.
    fn placement(&mut self, p: Ids<'_>) -> u8 {
        if take(&mut self.placement, p.count(), p.iter()) {
            moved::PLACEMENT
        } else {
            0
        }
    }

    /// Takes `at`: the bit, when it moved.
    fn at(&mut self, at: u64) -> u8 {
        if self.at == at {
            return 0;
        }
        self.at = at;
        moved::AT
    }
}

/// Takes a read list of `count` peer ids into a held one in one pass,
/// each written over in place, so the bytes are read once and a list of
/// the same length makes no heap call: whether it moved.
fn take(held: &mut Vec<u64>, count: u64, read: impl Iterator<Item = u64>) -> bool {
    let mut moved = len64(held) != count;
    let mut kept = 0;
    for (k, p) in read.enumerate() {
        match held.get_mut(k) {
            Some(h) if *h == p => {}
            Some(h) => {
                *h = p;
                moved = true;
            }
            None => held.push(p),
        }
        kept = k + 1;
    }
    held.truncate(kept);
    moved
}

/// A fold version, as a group's log names it (SHAPES 8, code 4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fold {
    /// `data`'s schedule version.
    pub schedule: u64,
    /// fero's fold version.
    pub fold: u64,
    /// The index of the entry it is in force from.
    pub index: u64,
}

/// A group's own records: what its own log's system records made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Own {
    group: u16,
    placement: Vec<u64>,
    placed: u64,
    settings: Option<(u64, u64)>,
    version: Option<(u8, u64)>,
    fold: Option<Fold>,
    incarnation: u64,
    recovered: u64,
    kept: Vec<u64>,
    /// The index of the entry from which the group takes no ask: the
    /// resource's drop (spec/DROP.md 2). The home group's is the home
    /// table's.
    closed: Option<u64>,
}

impl Own {
    /// Group `group`'s own records, with none applied.
    #[must_use]
    pub fn new(group: u16) -> Own {
        Own {
            group,
            placement: Vec::new(),
            placed: 0,
            settings: None,
            version: None,
            fold: None,
            incarnation: 0,
            recovered: 0,
            kept: Vec::new(),
            closed: None,
        }
    }

    /// Applies one system record of the group's own log, as
    /// [`Home::apply`] takes one of the home log's.
    ///
    /// # Errors
    /// As [`Home::apply`].
    pub fn apply(&mut self, index: u64, record: &[u8]) -> Result<Applied, Refused> {
        let s = read(record)?;
        Ok(match s.body {
            Body::Placement(p) => {
                self.placement.clear();
                self.placement.extend(p.iter());
                self.placed = index;
                Applied::Placement
            }
            Body::SettingsTaken(v) => {
                // HEAL 2.14: a take-up only above the last
                // (`meta-catalog.5`, `version::taken_up`).
                if !crate::version::taken_up(self.settings.map_or(0, |(x, _)| x), v) {
                    return Ok(Applied::Nothing);
                }
                self.settings = Some((v, index));
                Applied::SettingsTaken
            }
            Body::VersionTaken(v) => {
                // HEAL 2.14: never lowered (`cluster-version.5`,
                // `version::raised`).
                if !crate::version::raised(self.version.map_or(0, |(x, _)| x), v) {
                    return Ok(Applied::Nothing);
                }
                self.version = Some((v, index));
                Applied::VersionTaken
            }
            Body::Fold { schedule, fold } => {
                self.fold = Some(Fold { schedule, fold, index });
                Applied::Fold
            }
            Body::Recover(r) if r.group == self.group => {
                // A recover always raises the incarnation: one not above
                // it is an old one.
                if r.incarnation <= self.incarnation {
                    return Ok(Applied::Nothing);
                }
                self.incarnation = r.incarnation;
                self.recovered = index;
                self.kept.clear();
                self.kept.extend(r.kept.iter());
                Applied::Recover
            }
            Body::Drop(DropStep::Closed) if self.group != 0 => {
                self.closed.get_or_insert(index);
                Applied::Drop
            }
            _ => Applied::Other,
        })
    }

    /// The room its lists hold, in bytes.
    #[cfg(feature = "tally")]
    #[must_use]
    pub fn room(&self) -> u64 {
        use crate::tally::cap;
        cap(&self.placement) + cap(&self.kept)
    }

    /// The group.
    #[must_use]
    pub fn group(&self) -> u16 {
        self.group
    }

    /// Whether the group is closed by the resource's drop: one that is not
    /// the home group.
    #[must_use]
    pub fn closed(&self) -> bool {
        self.closed.is_some()
    }

    /// The stored placement, in its order; empty before one.
    #[must_use]
    pub fn placement(&self) -> &[u64] {
        &self.placement
    }

    /// The index of the entry that holds the stored placement.
    #[must_use]
    pub fn placed(&self) -> u64 {
        self.placed
    }

    /// The settings version the group took up, and the index it is in
    /// force from.
    #[must_use]
    pub fn settings(&self) -> Option<(u64, u64)> {
        self.settings
    }

    /// The resource version the group took up, and the index it is in
    /// force from.
    #[must_use]
    pub fn version(&self) -> Option<(u8, u64)> {
        self.version
    }

    /// The fold version in force, from its index.
    #[must_use]
    pub fn fold(&self) -> Option<Fold> {
        self.fold
    }

    /// The group's incarnation, as its last recover raised it; 0 before
    /// any.
    #[must_use]
    pub fn incarnation(&self) -> u64 {
        self.incarnation
    }

    /// The copies its last recover kept, rising.
    #[must_use]
    pub fn kept(&self) -> &[u64] {
        &self.kept
    }
}
