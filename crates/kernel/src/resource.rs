//! An open resource as Node keeps it: its two groups, and what each has
//! beside it.

use alloc::string::String;

use rule::rule;
use wire::answer::Shape;
use wire::num::ix;
use wire::slot::{SLOTS, SPLIT};

use crate::chunks::Chunks;
use crate::group::Group;
use crate::index::Key;
use crate::input::GroupOpts;

/// What a reader of a resource's group says if this Node does not hold
/// it: under `Threads::One` it holds both, and under `Threads::Group` the
/// hub hands a thread only its own group's work (spec/SHELL.md 2.15).
pub(crate) const HELD: &str = "kernel: a group this Node holds";

/// One group of an open resource, and what Node keeps beside it.
#[derive(Debug)]
pub(crate) struct Held {
    /// The group.
    pub(crate) g: Group,
    /// The term this copy leads in, from `Gained` to `Lost`.
    pub(crate) term: Option<u64>,
    /// Whether a sealed batch waits for its `Appended`.
    pub(crate) waits: bool,
    /// Raft dropped a batch: when the wait of what it put back ends, in
    /// steady milliseconds ([`Held::again`]).
    pub(crate) dropped: Option<u64>,
    /// The last commit index Raft gave.
    pub(crate) commit: Option<u64>,
    /// Whether the group's window owes the next take a notice or a
    /// read-again item, as the last apply left it.
    pub(crate) owes: bool,
    /// The server known to lead the group, by its number.
    pub(crate) leader: Option<u32>,
    /// Who leads next, as said since the gain, by a `Dropped`'s target or
    /// a leader fact: the leader known once this copy loses.
    pub(crate) target: Option<u32>,
    /// The index the life's first `Committed` named: once it is applied,
    /// `flow` is told the group is loaded.
    pub(crate) loads: Option<u64>,
    /// Whether `flow` was told so.
    pub(crate) loaded: bool,
    /// Under `Threads::Group`: the last term a leader-known word named,
    /// and the term, leader and holder last handed to the other group's
    /// thread as form 1.
    pub(crate) heard: u64,
    pub(crate) told: Option<(u64, Option<u32>, String)>,
    /// A save of it under way, and a load (`saves.rs`).
    pub(crate) save: Option<crate::saves::Saving>,
    pub(crate) load: Option<crate::snap::Load>,
    /// The sessions a loaded `#sessions` group's log lapsed wait for every
    /// other thread to hold them (`handoff.rs`): it is not ready until then.
    pub(crate) lapsing: bool,
}

impl Held {
    /// Whether it is held and applied to the commit Raft last gave.
    pub(crate) fn caught_up(&self) -> bool {
        !self.lapsing && self.commit.is_some_and(|c| self.g.applied() >= c)
    }
}

/// One open resource: its id, its name, its two groups over one `Chunks`,
/// and whether its kind 10 item was queued.
#[derive(Debug)]
pub(crate) struct Resource {
    pub(crate) id: [u8; 16],
    pub(crate) name: String,
    pub(crate) chunks: Chunks,
    pub(crate) groups: [Option<Held>; 2],
    pub(crate) opened: bool,
    /// Under `Threads::Group`, what this thread knows of the other group,
    /// by its hand-offs.
    pub(crate) other: Other,
    /// Its founding, on the home group's Node; the home tables its system
    /// records fill (spec/HEAL.md 2.3).
    pub(crate) founds: crate::opens::Founds,
    pub(crate) homes: Option<alloc::boxed::Box<crate::opens::Homes>>,
    /// Its methods' names as this server's open gave them, empty for none:
    /// what a refused plain write is told (spec/METHODS.md pick 15).
    pub(crate) methods: String,
    /// Whether its open said `check`: a write waits for the app's own check
    /// (`checks.rs`).
    pub(crate) checked: bool,
    /// Ready at a wake: its kind 10 stays owed to the next take, though a
    /// commit comes before its apply in between (`main-wake.1`).
    pub(crate) woke: bool,
    /// Set while another server start holds the table (`lost.rs`).
    pub(crate) lost: Option<crate::lost::Lost>,
    /// What rows it holds, as this server's open says, and as its log says
    /// once its settings record is applied here (`resource-shape.1`).
    pub(crate) said: Shape,
    pub(crate) shape: Shape,
    /// Whether its kind 10 waits for that record: this server founds it
    /// not, and boot did not say that the journal holds its first entry.
    pub(crate) unheard: bool,
}

/// The other group of a resource, as its thread's hand-offs tell it
/// (spec/SHELL.md 2.15's forms).
#[derive(Debug, Default)]
pub(crate) struct Other {
    /// Form 1: its term and the leader it knows, and the other live server of
    /// this folder that holds it, `""` for none.
    pub(crate) leader: Option<(u64, Option<u32>)>,
    pub(crate) holder: String,
    /// Form 5, on the home thread: group 1's leader and row count, once it
    /// is held and applied.
    pub(crate) half: Option<(Option<u32>, u64)>,
    /// On group 1's thread: whether it handed form 5.
    pub(crate) halved: bool,
}

impl Resource {
    /// Whether its log says other rows than this server's open
    /// (`resource-shape.1`): its kind 10 goes at once and the main thread
    /// closes it, and till then this copy, whose rows the open's word made,
    /// serves none and judges nothing.
    pub(crate) fn differs(&self) -> bool {
        self.said != self.shape
    }

    /// Its log's settings record, once applied, says what rows it holds.
    pub(crate) fn hears(&mut self) {
        if let Some(s) = self.homes.as_ref().and_then(|h| h.home.settings()) {
            // Off, the open's own word stays.
            self.unheard = false;
            self.shape = rule!("resource-shape.1", crate::line::shape_of(&s.options), off = self.said);
        }
    }

    /// Whether every group this Node holds is held and applied and the
    /// kind 10 item is not queued yet (`open.2`'s Rust half), its log's word
    /// known. Under
    /// `Threads::Group` only the home thread gives kind 10, once group 1's
    /// half has come too (form 5).
    pub(crate) fn ready(&self) -> bool {
        let applied = self.groups.iter().flatten().all(Held::caught_up);
        let both = match &self.groups {
            [Some(_), Some(_)] => true,
            [Some(_), None] => self.other.half.is_some(),
            _ => return false,
        };
        let whole = applied && both && !self.unheard && self.founds == crate::opens::Founds::No;
        !self.opened && (self.woke || self.differs() || whole)
    }

    /// Whether a change a group here applied waits for a gather.
    pub(crate) fn ungathered(&self) -> bool {
        self.groups.iter().flatten().any(|h| h.owes)
    }

    /// Whether this Node holds group `group`.
    pub(crate) fn holds(&self, group: u16) -> bool {
        self.groups.get(ix(u32::from(group))).is_some_and(Option::is_some)
    }

    /// The one group this Node holds, or none where it holds both.
    pub(crate) fn only(&self) -> Option<u16> {
        match &self.groups {
            [Some(_), Some(_)] => None,
            [home, _] => Some(u16::from(home.is_none())),
        }
    }
}

/// A resource's group `group`, made: 4,096 slots, its half of them held,
/// its key index keyed by the life's key `key` ([`Key::group`]).
pub(crate) fn made(id: [u8; 16], group: u16, key: &Key) -> Held {
    let half = u32::from(SPLIT);
    let held = (u32::from(group) * half, half);
    let o = GroupOpts { resource: id, group, slots: u32::from(SLOTS), held, key: key.group(&id, group) };
    Held {
        g: Group::new(&o),
        term: None,
        waits: false,
        dropped: None,
        commit: None,
        owes: false,
        leader: None,
        target: None,
        loads: None,
        loaded: false,
        heard: 0,
        told: None,
        save: None,
        load: None,
        lapsing: false,
    }
}
