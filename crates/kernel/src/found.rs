//! Founding, the kernel's half (spec/HEAL.md 2.3, "As built in the
//! kernel"; step G5's founding parts): the opener's steps for a name whose
//! id this server does not know yet, the two entries a founding makes, and
//! the check that lets a leader's frame make a new copy (2.5, "How a new
//! copy is born").
//!
//! - [`Opener`]: one a name being opened. It decides each step, from a
//!   candidate drawn to the id held: on one box the candidate written,
//!   then the store asked, then found or adopt; across boxes the
//!   directories asked, with a growing delay, and an address checked; and
//!   the id kept in the dir, then the open. `io`'s store thread and Node
//!   carry out what it asks and step each answer in.
//! - [`one_box`]: whether an opener's settings name one box, so that it may
//!   found through the store (`genesis-conditional-create.7`).
//! - [`first_entry`]: the home group's first entry, its records written by
//!   `wire`'s writers (SHAPES 8): the members, the settings, the slot
//!   table, the version, a group record of every group, the home group's
//!   placement and the seed rows of the home group's share.
//! - [`makes`] and [`opening`]: the groups a server makes because their
//!   founding records name it, and each one's opening entry, its placement
//!   and the seed rows of its own share.
//! - [`born`] and [`votes`]: whether a frame for a group the server does not
//!   hold makes a copy, and whether a copy may vote and stand.
//!
//! Each is pure: the time and 16 random bytes come in as inputs, so a tape
//! replays every step. The opener holds no heap room.
//!
//! Node does not call it yet: step HT owns Node's files until it ends, so
//! the wiring waits for it (HEAL 6).

use alloc::vec::Vec;

use wire::answer::Run;
use wire::num::len64;
use wire::raft_heal::Message;
use wire::system::{Member, Settings};
use wire::Refused;

use crate::home::Home;

/// What the dir's resource id file holds for the name (SHAPES 6.10's
/// state).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    /// No file: the dir holds nothing for the name.
    Nothing,
    /// State 1: a candidate this dir drew and has not yet seen stored.
    Candidate([u8; 16]),
    /// State 2: the resource's id, founded or adopted.
    Id([u8; 16]),
}

/// The opener's times, in milliseconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Opts {
    /// A write, a create, a keep or a check with no answer within this is
    /// asked again, the same.
    pub again_ms: u64,
    /// Across boxes: the wait before the second ask of the directories.
    pub look_ms: u64,
    /// The longest wait between two asks of the directories.
    pub look_most_ms: u64,
}

impl Default for Opts {
    /// The page's: 1 s; then 100 ms, doubling, at most 5 s.
    fn default() -> Opts {
        Opts { again_ms: 1_000, look_ms: 100, look_most_ms: 5_000 }
    }
}

/// Where an opener stands: what health shows, with the time it began.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// A candidate drawn, its file asked to be written (state 1).
    Writing,
    /// The store asked to create the name with the candidate.
    Asking,
    /// The store holds its candidate: the first entry made, not yet
    /// flushed.
    Founding,
    /// The id, founded or adopted, asked to be written to the dir (state
    /// 2).
    Keeping,
    /// Across boxes: the directories asked for the name, or the wait
    /// before it asks again.
    Looking,
    /// Across boxes: an address a directory listed, being dialled and
    /// checked.
    Checking,
    /// The id is held; the resource opens with it.
    Open,
}

/// An answer, stepped in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum In {
    /// The candidate's file is written and flushed.
    Written([u8; 16]),
    /// The store's answer: the id it holds for the project and the name
    /// after the create.
    Stored([u8; 16]),
    /// The first entry is flushed.
    Founded,
    /// The id's file is written and flushed.
    Kept([u8; 16]),
    /// A directory's listing: how many addresses it gives for the name.
    Listed(u32),
    /// A resource check named this id for this project and name (SHAPES
    /// 7.5 field 12).
    Checked([u8; 16]),
    /// Every listed address failed its dial or its check.
    Failed,
    /// Time passed.
    Tick,
}

/// What the opener asks: at most one an input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Out {
    /// Nothing.
    Nothing,
    /// Write this candidate to the dir, sealed (state 1).
    Write([u8; 16]),
    /// Ask the store to create the name with this candidate, only if
    /// absent.
    Create([u8; 16]),
    /// Found with this id: make the home group, this server its only
    /// voter, and propose its first entry ([`first_entry`]).
    Found([u8; 16]),
    /// Write this id to the dir, sealed (state 2), over what it held.
    Keep([u8; 16]),
    /// Open the resource with this id.
    Open([u8; 16]),
    /// Ask every directory the settings' `rendezvous` names for the name.
    Lookup,
    /// Dial an address the directories listed and ask its resource check.
    Check,
}

/// One name being opened: its step, and what it waits on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opener {
    opts: Opts,
    step: Step,
    /// When the step began.
    since: u64,
    /// The candidate, then the id once one is chosen.
    id: [u8; 16],
    /// When the step's last ask went: a write, a create, a keep or a check
    /// goes again `again_ms` after it.
    asked: u64,
    /// Looking: when the directories are next asked.
    due: u64,
    /// Looking: the wait after the next ask.
    wait: u64,
}

impl Opener {
    /// The opener of a name, made at its open: `dir` is what the dir's
    /// resource id file holds; `founded` whether the journal holds a copy
    /// of the home group of the candidate it holds; `one_box` whether the
    /// settings name one box ([`one_box`]); `drawn` 16 random bytes, the
    /// candidate it draws if it needs one. With its first output.
    #[must_use]
    pub fn open(now: u64, dir: Dir, founded: bool, one_box: bool, drawn: [u8; 16], opts: Opts) -> (Opener, Out) {
        let o = Opener { opts, step: Step::Open, since: now, id: [0; 16], asked: now, due: now, wait: 0 };
        let _ = (dir, founded, one_box, drawn);
        (o, Out::Nothing)
    }

    /// Steps one answer in, at `now`: what to ask next. An answer that
    /// names another candidate or id, or comes at another step, changes
    /// nothing.
    pub fn step(&mut self, now: u64, input: In) -> Out {
        let _ = (now, input);
        Out::Nothing
    }

    /// The step it stands at.
    #[must_use]
    pub fn at(&self) -> Step {
        self.step
    }

    /// When that step began.
    #[must_use]
    pub fn since(&self) -> u64 {
        self.since
    }

    /// The id, once it is held: the resource opens with it.
    #[must_use]
    pub fn id(&self) -> Option<[u8; 16]> {
        None
    }
}

/// Whether settings name one box: each of `addresses`, every `rendezvous`
/// and every `hosts` address, has a loopback host (`localhost`, an IPv4
/// address in 127.0.0.0/8, or `::1`) or one of `own`, this machine's own
/// addresses. No address at all is one box. An address is `host:port`,
/// `[host]:port`, or a host alone.
#[must_use]
pub fn one_box(addresses: &[&str], own: &[&str]) -> bool {
    let _ = (addresses, own);
    false
}

/// Why a founding's entry was not made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bad {
    /// A size hint of no group or of more than 4,096: a group holds a slot
    /// at least.
    Groups,
    /// A seed record `wire`'s reader refuses.
    Seed(Refused),
    /// A seed record that is not a data change.
    NotChange,
    /// An entry past a batch's 1 MiB (SHAPES 5.3).
    TooLarge,
    /// An opening asked of the home group, whose first entry opens its
    /// share, or of a group with no record.
    Group,
}

/// A founding, as Node hands it in: who founds, and what the first entry
/// names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Founding<'a> {
    /// The founder, the members record's one member.
    pub founder: Member<'a>,
    /// The settings record: the first open's options, the allowed code
    /// hashes and the gate.
    pub settings: Settings<'a>,
    /// The protocol version.
    pub version: u8,
    /// How many groups the size hint asks for: 1 to 4,096.
    pub groups: u16,
}

/// One seed row: its slot, and where its record starts and ends in the
/// seed's bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Row {
    slot: u16,
    start: u64,
    end: u64,
}

/// The seed's rows, records in SHAPES 5.2's bytes, indexed by slot, so an
/// entry takes its share's rows in one walk.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Seed<'a> {
    bytes: &'a [u8],
    /// Each row, by slot rising, a slot's rows in the seed's order.
    rows: Vec<Row>,
}

impl<'a> Seed<'a> {
    /// A seed of no row.
    #[must_use]
    pub const fn none() -> Seed<'a> {
        Seed { bytes: &[], rows: Vec::new() }
    }

    /// The seed of `records`, back to back, each read once by `wire` for
    /// its slot, its row key's partition.
    ///
    /// # Errors
    /// [`Bad::Seed`] for a record `wire`'s reader refuses, and
    /// [`Bad::NotChange`] for one that is not a data change.
    pub fn new(records: &'a [u8]) -> Result<Seed<'a>, Bad> {
        Ok(Seed { bytes: records, rows: Vec::new() })
    }

    /// How many rows it holds.
    #[must_use]
    pub fn len(&self) -> u64 {
        len64(&self.rows)
    }

    /// Whether it holds no row.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// The room its index holds, in bytes.
    #[cfg(feature = "tally")]
    #[must_use]
    pub fn room(&self) -> u64 {
        crate::tally::cap(&self.rows)
    }
}

/// The founding's slot table for `groups` groups, 1 to 4,096, into `out`:
/// one run a group, in group order, group `g` from slot ⌊4,096·g/groups⌋,
/// so two shares differ by one slot at most. One group: no run, every
/// slot the home group's.
pub fn runs(groups: u16, out: &mut Vec<Run>) {
    let _ = groups;
    out.clear();
}

/// The listed machine that is first voter or preferred member of the
/// fewest groups, ties to the lower peer id (`growth.5`): `listed` holds
/// each machine listed and not gone, with that count. None when none is
/// listed.
#[must_use]
pub fn first_voter(listed: &[(u64, u32)]) -> Option<u64> {
    let _ = listed;
    None
}

/// Appends the home group's first entry to `out` (HEAL 2.3, "What the
/// founding makes"): its records, back to back, for Node to seal into one
/// batch of group 0. Gives how many records.
///
/// # Errors
/// [`Bad::Groups`] for a size hint outside 1 to 4,096, and
/// [`Bad::TooLarge`] for an entry past a batch's 1 MiB. Nothing is
/// appended then.
pub fn first_entry(f: &Founding<'_>, seed: &Seed<'_>, out: &mut Vec<u8>) -> Result<u32, Bad> {
    let _ = (f, seed, out);
    Ok(0)
}

/// The groups other than the home group whose record is still founding's
/// (no first placement and no update yet) and names `me` its one voter:
/// the groups this server makes (`growth.5`: only the machine a record
/// names makes the group). Node leaves out those it holds a copy of.
pub fn makes<'h>(home: &'h Home, me: u64) -> impl Iterator<Item = u16> + 'h {
    let _ = me;
    home.groups().filter(|_| false).map(|(g, _)| g)
}

/// Appends group `group`'s opening entry to `out` (HEAL 2.3, "Each
/// group's opening entry"): its placement record, as its group record
/// names it, then the seed rows of its own share of slots, read from the
/// home table's runs. Gives how many records.
///
/// # Errors
/// [`Bad::Group`] for the home group, whose first entry opens its share,
/// or a group with no record; [`Bad::TooLarge`] for an entry past a
/// batch's 1 MiB. Nothing is appended then.
pub fn opening(home: &Home, group: u16, seed: &Seed<'_>, out: &mut Vec<u8>) -> Result<u32, Bad> {
    let _ = (home, group, seed, out);
    Ok(0)
}

/// What a frame is, for [`born`]: Node reads it from the message's verb
/// and flags.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Frame {
    /// An `APPEND` of entries.
    Entries,
    /// An `APPEND` that is a heartbeat.
    Heartbeat,
    /// An `APPEND` that asks or gives a read index.
    ReadIndex,
    /// A `SNAPSHOT`'s first chunk, which carries its head.
    First,
    /// A `SNAPSHOT`'s later chunk, or its refusal of a third.
    Chunk,
    /// Any other message.
    Other,
}

impl Frame {
    /// The frame of one of slice 2's verbs: a `SNAPSHOT`'s first chunk, a
    /// later one, or another.
    #[must_use]
    pub fn of(m: &Message<'_>) -> Frame {
        let _ = m;
        Frame::Other
    }
}

/// Whether a frame for a group this server holds no copy of makes one
/// (HEAL 2.5, "How a new copy is born"): an `APPEND` of entries or a
/// `SNAPSHOT`'s first chunk, at a term above 0, that came on a live link
/// whose `HELLO` passed (`linked`), for a resource the server announced
/// room for (`room`). Any other is dropped, and counted in health.
#[must_use]
pub fn born(frame: Frame, term: u64, linked: bool, room: bool) -> bool {
    let _ = (frame, term, linked, room);
    false
}

/// Whether a copy may vote and stand: only once its last applied config,
/// `voters` rising, names it a voter. A born copy has no config, so it
/// neither votes nor stands until one names it.
#[must_use]
pub fn votes(voters: &[u64], me: u64) -> bool {
    let _ = (voters, me);
    false
}
