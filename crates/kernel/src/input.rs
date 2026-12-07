//! The door's inputs (DESIGN 2.4): what a caller hands a group, one step at
//! a time.
//!
//! Each input is one event of the leader-path page, E2 to E13. Raft is
//! driven from outside, so its facts come in as plain numbers and the log's
//! entries as bytes. Nothing here reads a clock: a time comes in as a
//! number too (`Seal`'s clock).

use wire::ask::AskParts;

use crate::effect::Reply;

/// What a group is, given once when it is made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GroupOpts {
    /// The resource's id, as a batch's head carries it (SHAPES 5.3 field
    /// 2).
    pub resource: [u8; 16],
    /// The group's number in its resource. The home group is 0.
    pub group: u16,
    /// How many slots the resource's partitions hash into (SHAPES 2): a
    /// power of two, so a slot is the hash masked, with no division. At
    /// most 65,536, since a slot is a `u16`.
    pub slots: u32,
    /// The one run of slots the group's log holds open (`slot-table.1`):
    /// its first slot and how many. The judge answers a write to any other
    /// slot `moved` at once. A server's two groups split the 4,096 slots at
    /// 2,048 (server/DESIGN.md 2.4); a group alone holds them all.
    pub held: (u32, u32),
}

impl GroupOpts {
    /// How many output slots a deriver's bare mark may name: the group's
    /// slot count, but at most the 4,096 a record's slot holds, which
    /// `wire` reads and no more (SHAPES 5.2 field 11). The judge leaves
    /// out a bare mark past it, and the apply and a gain's fold read one
    /// past it as a fault (the deriver's design, 2.9, call 2).
    pub(crate) fn bare_slots(&self) -> u32 {
        self.slots.min(u32::from(wire::slot::SLOTS))
    }
}

/// One entry of the log as Raft holds it: its index, its term and its
/// bytes. The bytes are a batch (SHAPES 5.3), or empty for Raft's own entry
/// at a new term.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry<'a> {
    pub index: u64,
    pub term: u64,
    pub data: &'a [u8],
}

/// One ask for the judge: the parts it reads (SHAPES 7.5), and the reply
/// token its answer carries back. The kernel never reads the token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ask<'a> {
    pub reply: Reply,
    pub parts: AskParts<'a>,
}

/// One input to a group, through [`crate::Group::step`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input<'a> {
    /// E2, E4: asks that reached this copy, which leads. Their keys are
    /// hashed first, then their key index entries touched, then both cache
    /// lines of their places, each pass over all the asks before the next,
    /// so the cache misses overlap (DESIGN 0 pick 3, 5.6 and B5's row).
    /// Then each is judged in order at the log end.
    Asks(&'a [Ask<'a>]),
    /// E3: the writes a handler handed down, as SHAPES 10.2's bytes. Stage
    /// D.
    HandIn(&'a [u8]),
    /// E5: close the open batch, stamped with this clock as writer time.
    Seal { clock: u64 },
    /// E5: the batch just sealed is in the log at this index and term.
    Appended { index: u64, term: u64 },
    /// E5: Raft dropped the batch just sealed. `target` is the server a
    /// leader transfer goes to, if Raft names one; `tail` is the log past
    /// the applied index (`writer-judging.11`).
    Dropped { target: Option<u32>, tail: &'a [Entry<'a>] },
    /// E6: the commit index is now `index`.
    Committed { index: u64 },
    /// E7, E11: apply the next committed entry.
    Apply(Entry<'a>),
    /// E8: this copy leads in `term`; `tail` is the log past the applied
    /// index, folded before any judgement.
    Gained { term: u64, tail: &'a [Entry<'a>] },
    /// E9: this copy no longer leads.
    Lost,
    /// E10: the log from index `from` on is cut.
    Cut { from: u64 },
    /// E13: close the window of notices and give it; reads are then as of
    /// this take.
    Take,
    /// E13: whether something listens to the rows. The notices switch at
    /// the next take.
    Listen(bool),
}
