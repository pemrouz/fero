//! The door's inputs (DESIGN 2.4): what a caller hands a group, one step at
//! a time.
//!
//! Each input is one event of the leader-path page, E2 to E13. Raft is
//! driven from outside, so its facts come in as plain numbers and the log's
//! entries as bytes. Nothing here reads a clock: a time comes in as a
//! number too (`Seal`'s clock).

use wire::ask::AskParts;
use wire::change::Steps;
use wire::record::Numbers;

use crate::effect::{Answer, Reply};
use crate::index::Key;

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
    /// The key the group's key index hashes by (DESIGN 7.2): Node's is the
    /// life's key's [`Key::group`]; the world and the tests hand in
    /// [`Key::FIXED`] or their own. No answer hangs on it, only where a
    /// key's entry sits.
    pub key: Key,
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

    /// The mask that takes a partition's hash to its slot (SHAPES 2).
    #[inline]
    pub(crate) fn mask(&self) -> u16 {
        u16::try_from(self.slots - 1).expect("kernel: at most 65,536 slots")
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

/// The batches a caller holds sealed and not yet applied, which the judge
/// reads through the door for the value at the log end (DESIGN 2.5, and
/// every value check, spec/SURFACE.md 5.6): the kernel keeps no log-end
/// value, and a sealed batch leaves the group with the caller. Only an ask
/// and a step's question read it ([`crate::Group::step_held`]), and only on a key
/// whose log end is past its applied version, a record of which sits in a
/// batch sealed and not yet applied: for a field write or remove, its
/// guard and its op among them, and for an op on a whole row. The kernel
/// copies nothing out of it and keeps nothing from it past the step.
pub trait Held {
    /// The bytes of the batch at `index`, as sealed; index 0 names the
    /// batch sealed last while it waits for its place in the log. `None`
    /// when the caller holds no such batch.
    fn batch(&self, index: u64) -> Option<&[u8]>;
}

/// Nothing held: what [`crate::Group::step`] gives the door. A caller that
/// applies each batch before its next asks holds none the judge needs.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoneHeld;

impl Held for NoneHeld {
    fn batch(&self, _: u64) -> Option<&[u8]> {
        None
    }
}

/// Batches held as a list of each one's index and bytes, found by a walk
/// from the newest: a test's or a world's.
impl<T: AsRef<[u8]>> Held for alloc::vec::Vec<(u64, T)> {
    fn batch(&self, index: u64) -> Option<&[u8]> {
        self.iter().rev().find(|(i, _)| *i == index).map(|(_, b)| b.as_ref())
    }
}

/// The same, held in a queue, oldest first: a test's or a bench's lag.
impl<T: AsRef<[u8]>> Held for alloc::collections::VecDeque<(u64, T)> {
    fn batch(&self, index: u64) -> Option<&[u8]> {
        self.iter().rev().find(|(i, _)| *i == index).map(|(_, b)| b.as_ref())
    }
}

/// One ask for the judge: the parts it reads (SHAPES 7.5), and the reply
/// token its answer carries back. The kernel never reads the token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ask<'a> {
    pub reply: Reply,
    pub parts: AskParts<'a>,
}

impl Ask<'_> {
    /// The answer to it that says `code` and no more.
    #[inline]
    pub(crate) fn answer(&self, code: u8) -> Answer {
        Answer::plain(self.reply, self.parts.copy, code)
    }

    /// Its stream's fields, as its record carries them.
    #[inline]
    pub(crate) fn numbers(&self) -> Numbers {
        let AskParts { stream, number, floor, .. } = self.parts;
        Numbers { stream, number, floor }
    }
}

/// One call for the judge (DESIGN 2.4, 2.5): its reply token, the numbers
/// every ask carries (SHAPES 7.5 fields 5 to 8 and 10), and its path's row
/// steps (field 12's first list). The kernel reads no method and no
/// argument: they stay with the caller, which finds its call again by the
/// token a take hands back ([`crate::CallUp`]). `wire`'s ask parts are a
/// write's alone, so a call's parts are drawn here until its frame reader
/// draws them (DESIGN 7.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CallAsk<'a> {
    pub reply: Reply,
    /// Field 5: the writer's stream.
    pub stream: u64,
    /// Field 6: the call's number in its stream.
    pub number: u64,
    /// Field 7: the writer's lowest unanswered number.
    pub floor: u64,
    /// Field 8: the copy number, 0 for a first send.
    pub copy: u64,
    /// Field 10: the number before.
    pub before: u64,
    /// Field 12: the path's row steps, never empty: a call with none is a
    /// root call, which no group's kernel takes. A list not yet walked:
    /// the judge reads the slot and the partition's name from the list's
    /// next step, so that step must be the first. A list any step of
    /// which was walked is the caller's fault, and the door panics on it.
    pub rows: Steps<'a>,
}

/// One input to a group, through [`crate::Group::step`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input<'a> {
    /// E2, E4: asks that reached this copy, which leads. Their keys are
    /// hashed first, then their key index entries touched, then both cache
    /// lines of their places, each pass over all the asks before the next,
    /// so the cache misses overlap (DESIGN 2.5, 5.6). Then each is judged
    /// in order at the log end. One that names the slot leader's own
    /// stream, as a call that does, is left out: only a step's write
    /// and what fero itself removes go in that stream (`step.rs`).
    Asks(&'a [Ask<'a>]),
    /// E2: one call that reached this copy, which leads, judged at the log
    /// end as an ask is: a repeat, a `gap`, or its take, which puts the
    /// take record in the open batch (`calls.rs`). A caller steps it
    /// between two steps of `Asks`, in arrival order.
    Call(CallAsk<'a>),
    /// E3: one question of a method that acts alone (`step.rs`), of a call
    /// this copy took. A caller steps a server's questions in the order its
    /// main thread asked them.
    Step(wire::step::Question<'a>),
    /// A look at asks of one slot, writes all, whose rows the app's check
    /// reads before they are judged (spec/RULES.md 3; `check.rs`). It
    /// changes nothing.
    Look(&'a [Ask<'a>]),
    /// The app's check refused this write, by this code, for the row with
    /// this key's bytes (`check.rs`).
    Refuse(&'a Ask<'a>, u8, &'a [u8]),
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
    /// E7, E11: apply the next committed entry, a batch this process read
    /// strictly before (a member's, at the link's read), opened by that
    /// read's mark: its length, its head and the checksum it carries are
    /// checked against the mark, but the checksum is not run again nor are
    /// its records read again (`batch-checksum.1`; spec/SHELL.md 2.6).
    /// From tail rows it applies as `Apply` does.
    Opened(Entry<'a>, wire::batch::Checked),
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
    /// E13: a take made ahead: as `Take`, but reads stay as of the take
    /// before until `Taken` (spec/ROWSTORE.md part 2).
    Ahead,
    /// E13: the main thread has the take made ahead, so reads are as of it
    /// and the closed window's copies go.
    Taken,
    /// E13: whether something listens to the rows. The notices switch at
    /// the next take.
    Listen(bool),
    /// A session's lapse has committed in `#sessions` (V5-54; DESIGN 6,
    /// stage L): Node gives each other group it holds the session's id, a
    /// stream with bit 63 clear, on applying its lease row's remove (the
    /// server page's 2.12 item 5). Every copy keeps it; it changes no
    /// attempt already taken. The first attempt of the session this group's
    /// leader meets past its repeats ends the session in the group's log.
    Lapsed { session: u64 },
}
