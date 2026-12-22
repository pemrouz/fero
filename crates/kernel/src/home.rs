//! The home records, the kernel's half (spec/HEAL.md 2.2, "As built in
//! the kernel"; step G5): the home table every copy of every group keeps,
//! and a group's own records.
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
//! its leader hint are found by the group's number, with no search and no
//! heap call.
//!
//! Node does not call it yet: step HT owns Node's files until it ends, so
//! the wiring waits for it (HEAL 6), with what `wire`'s second half owes:
//! its readers of a batch and a record taking kind 4, so a group's apply
//! reaches its system records.

use alloc::string::String;
use alloc::vec::Vec;

use wire::answer::Run;
use wire::system::Members;
use wire::Refused;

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
    /// proposal, a late update, a founding record outside the first entry,
    /// a record of a group with no record, or one the table already held.
    Nothing,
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
    /// Its preferred member, 0 for none.
    pub preferred: u64,
    /// The group's own log index the record reflects.
    pub at: u64,
}

/// One group's record, as the table keeps it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Rec {
    made: bool,
    incarnation: u64,
    leader: u64,
    preferred: u64,
    at: u64,
    voters: Vec<u64>,
    learners: Vec<u64>,
    placement: Vec<u64>,
}

/// The home table: a resource's home records, as the home log's applied
/// records made them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Home {
    /// The index of the first entry the table took a record from: the
    /// resource's first entry.
    first: Option<u64>,
    /// The index of the last entry a record was applied from.
    index: u64,
    members: Vec<Member>,
    /// The members record's bytes as applied, for the table of machines.
    record: Vec<u8>,
    settings: Option<Settings>,
    runs: Vec<Run>,
    version: u8,
    groups: Vec<Rec>,
    /// Each peer some record has named preferred member, rising, with how
    /// many records name it now.
    prefers: Vec<(u64, u32)>,
}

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
    ///
    /// # Panics
    /// When `index` is below the last record's: the caller's fault.
    pub fn apply(&mut self, index: u64, record: &[u8]) -> Result<Applied, Refused> {
        let _ = (index, record);
        Ok(Applied::Nothing)
    }

    /// Group `group`'s record, if founding made one.
    #[must_use]
    pub fn record(&self, group: u16) -> Option<Record<'_>> {
        let _ = group;
        None
    }

    /// Group `group`'s preferred member: 0 for none, or for a group with no
    /// record.
    #[must_use]
    pub fn preferred(&self, group: u16) -> u64 {
        let _ = group;
        0
    }

    /// Group `group`'s incarnation, if it has a record.
    #[must_use]
    pub fn incarnation(&self, group: u16) -> Option<u64> {
        let _ = group;
        None
    }

    /// Group `group`'s leader hint: 0 for none, or for a group with no
    /// record.
    #[must_use]
    pub fn leader(&self, group: u16) -> u64 {
        let _ = group;
        0
    }

    /// Every group's record, by number, rising.
    pub fn groups(&self) -> impl Iterator<Item = (u16, Record<'_>)> {
        core::iter::empty()
    }

    /// How many groups' records name `peer` preferred member.
    #[must_use]
    pub fn prefers(&self, peer: u64) -> u32 {
        let _ = peer;
        0
    }

    /// Whether group `group`'s record shows a config that leaves `peer`
    /// out, so `peer`'s removed copy may delete its files
    /// (`meta-directory.4`). False for a group with no record.
    #[must_use]
    pub fn without(&self, group: u16, peer: u64) -> bool {
        let _ = (group, peer);
        false
    }

    /// The members, rising by peer id.
    #[must_use]
    pub fn members(&self) -> &[Member] {
        &self.members
    }

    /// The member of peer id `peer`, if the record names it.
    #[must_use]
    pub fn member(&self, peer: u64) -> Option<&Member> {
        let _ = peer;
        None
    }

    /// The members record as applied, read again by `wire`, for the table
    /// of machines (`Machines::members`); none before the first.
    #[must_use]
    pub fn members_record(&self) -> Option<Members<'_>> {
        None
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

    /// The group that holds slot `slot`.
    #[must_use]
    pub fn group_of(&self, slot: u16) -> u16 {
        let _ = slot;
        0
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

    /// The index of the last entry a record was applied from, whatever
    /// it changed: the index the table stands at.
    #[must_use]
    pub fn index(&self) -> u64 {
        self.index
    }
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
    index: u64,
    placement: Vec<u64>,
    placed: u64,
    settings: Option<(u64, u64)>,
    version: Option<(u8, u64)>,
    fold: Option<Fold>,
    incarnation: u64,
    kept: Vec<u64>,
}

impl Own {
    /// Group `group`'s own records, with none applied.
    #[must_use]
    pub fn new(group: u16) -> Own {
        Own {
            group,
            index: 0,
            placement: Vec::new(),
            placed: 0,
            settings: None,
            version: None,
            fold: None,
            incarnation: 0,
            kept: Vec::new(),
        }
    }

    /// Applies one system record of the group's own log, as
    /// [`Home::apply`] takes one of the home log's.
    ///
    /// # Errors
    /// As [`Home::apply`].
    ///
    /// # Panics
    /// As [`Home::apply`].
    pub fn apply(&mut self, index: u64, record: &[u8]) -> Result<Applied, Refused> {
        let _ = (index, record);
        Ok(Applied::Nothing)
    }

    /// The group.
    #[must_use]
    pub fn group(&self) -> u16 {
        self.group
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

    /// The index of the last entry a record was applied from, whatever
    /// it changed: the index the table stands at.
    #[must_use]
    pub fn index(&self) -> u64 {
        self.index
    }
}
