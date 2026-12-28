//! Founding, the kernel's half (spec/HEAL.md 2.3, "As built in the
//! kernel"): the opener's steps for a name whose id this server does not
//! know yet, the two entries a founding makes, and the check that lets a
//! leader's frame make a new copy (2.5, "How a new copy is born").
//!
//! - [`Opener`]: one a name being opened. It decides each step, from a
//!   candidate drawn to the id held: on one box the candidate written,
//!   then the store asked, then found or adopt; across boxes the
//!   directories asked, with a growing delay, and an address checked; and
//!   the id kept in the dir, then the open. `io`'s store thread and Node
//!   carry out what it asks and step each answer in.
//! - [`one_box`]: whether an opener's settings name one box, so that it may
//!   found through the store (`genesis-conditional-create.7`).
//! - [`check`]: one check of the whole founding, run before an opener may
//!   write a candidate or ask the store, so nothing is asked that cannot
//!   be founded.
//! - [`first_entry`]: the home group's first entry, its records written by
//!   `wire`'s writers (SHAPES 8): the members, the settings, the slot
//!   table, the version, a group record of every group, the home group's
//!   placement and the seed rows of the home group's share.
//! - [`makes`] and [`opening`]: the groups a server makes because their
//!   founding records name it and the journal holds no opening of them
//!   ([`Held`]), and each one's opening entry, its placement and the seed
//!   rows of its own share.
//! - [`born`] and [`votes`]: whether a frame for a group the server does not
//!   hold makes a copy, and whether a copy may vote and stand.
//!
//! Each is pure: the time and 16 random bytes come in as inputs, so a tape
//! replays every step. The opener holds no heap room.
//!
//! Node does not call it yet: the wiring is owed (HEAL 6, "Owed to Node
//! and the front").

use alloc::vec::Vec;

use rule::rule;
use wire::answer::Run;
use wire::num::{ix, ix64, len64, put_u16};
use wire::raft_heal::{Message, Snapshot, Verb};
use wire::record::Body as RecordBody;
use wire::slot::{SLOTS, SLOT_MASK};
use wire::system::{
    put_group, put_members, put_placement, put_record, put_settings, put_slot_table, put_version, GroupKind,
    GroupRecord, Member, Settings,
};
use wire::value::Keys;
use wire::{Reader, Refused};

use crate::batch::ROOM_MOST;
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

/// What the journal holds of one group, as Node reads it from the
/// group's restored log (HEAL 2.3, "What the journal holds of a group").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Held {
    /// No copy of the group.
    Nothing,
    /// A copy whose log holds no batch: made, and perhaps its leader's
    /// empty entry or a config entry flushed, but not its first entry.
    Copy,
    /// A copy whose log or snapshot holds an entry with a batch,
    /// committed or not: the group's first entry (the home group's first
    /// entry, or another group's opening), since its leader proposes
    /// nothing before it.
    First,
}

/// One resource id file the dir held at boot, as `io` reads it
/// (`NodeOpts.ids`; SHAPES 6.1's node settings): the name, what the file
/// holds and, for its id, what the journal holds of its home group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Known<'a> {
    /// The name.
    pub name: &'a str,
    /// The file's state and id.
    pub dir: Dir,
    /// What the journal holds of the id's home group.
    pub home: Held,
}

impl<'a> Known<'a> {
    /// The id file of a name founded before: `id` kept, the journal
    /// holding its home group's first entry.
    #[must_use]
    pub const fn kept(name: &'a str, id: [u8; 16]) -> Known<'a> {
        Known { name, dir: Dir::Id(id), home: Held::First }
    }
}

/// SHAPES 6.1's name hash of `name` in `project`: FNV-1a 64 over the
/// project's UTF-8, the byte 0, the name's UTF-8 and the byte 0, then over
/// the same bytes with that last byte 1, each hash low byte first. It names
/// a resource id file and a store object, and a member by its address; a
/// resource's id is the one founded or adopted (HEAL 2.3).
/// A `const fn`, so a table of known ids may be a constant.
#[must_use]
pub const fn name_hash(project: &str, name: &str) -> [u8; 16] {
    /// FNV-1a 64 carried on from `h` over `b`.
    const fn on(mut h: u64, b: &[u8]) -> u64 {
        let mut i = 0;
        while i < b.len() {
            h = (h ^ b[i] as u64).wrapping_mul(0x0000_0100_0000_01b3);
            i += 1;
        }
        h
    }
    let head = on(on(on(0xcbf2_9ce4_8422_2325, project.as_bytes()), &[0]), name.as_bytes());
    let (lo, hi) = (on(head, &[0]).to_le_bytes(), on(head, &[1]).to_le_bytes());
    let mut id = [0; 16];
    let mut i = 0;
    while i < 8 {
        id[i] = lo[i];
        id[i + 8] = hi[i];
        i += 1;
    }
    id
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
    /// On one box, the founding check failed ([`check`]): nothing was
    /// written or asked.
    Refused,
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
    /// Refuse the open: the founding check's answer ([`check`]).
    Refuse(Bad),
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
    /// resource id file holds; `home` what the journal holds of the home
    /// group of the candidate it holds, founded only by its first entry
    /// (a copy with none is founded on again); `one_box` whether the
    /// settings name one box ([`one_box`]); `fits` the founding check's
    /// answer ([`check`]), read only by an opener that may found; `drawn`
    /// 16 random bytes, the candidate it draws if it needs one. With its
    /// first output.
    #[must_use]
    pub fn open(
        now: u64,
        dir: Dir,
        home: Held,
        one_box: bool,
        fits: Result<(), Bad>,
        drawn: [u8; 16],
        opts: Opts,
    ) -> (Opener, Out) {
        let mut o =
            Opener { opts, step: Step::Open, since: now, id: [0; 16], asked: now, due: now, wait: opts.look_ms };
        let out = match dir {
            // `genesis-conditional-create.6`: a dir that holds the id opens
            // with it and asks nothing, so it never founds. Off, it is
            // taken as a dir with no id.
            Dir::Id(id) if rule!("genesis-conditional-create.6", true, off = false) => {
                o.id = id;
                Out::Open(id)
            }
            // Founded in a life that ended before it kept the id: its
            // first entry is held. A copy with no first entry is no
            // founding, as the leader's empty entry makes one.
            Dir::Candidate(c) if home == Held::First => o.keep(now, c),
            _ if !one_box => o.look(now),
            // On one box nothing is written or asked unless the whole
            // founding fits: the store's answer may name this candidate.
            _ if fits.is_err() => {
                o.go(Step::Refused, now);
                fits.err().map_or(Out::Nothing, Out::Refuse)
            }
            // A candidate already written goes to the store at once: a
            // create of a name already stored answers the stored id.
            Dir::Candidate(c) => {
                o.id = c;
                o.ask(now)
            }
            _ => {
                o.id = candidate(drawn);
                o.write(now)
            }
        };
        (o, out)
    }

    /// Steps one answer in, at `now`: what to ask next. An answer that
    /// names another candidate or id, or comes at another step, changes
    /// nothing.
    pub fn step(&mut self, now: u64, input: In) -> Out {
        match (self.step, input) {
            (Step::Writing, In::Written(c)) if c == self.id => self.ask(now),
            (Step::Asking, In::Stored(s)) => {
                // `genesis-conditional-create.3`: it founds only when the
                // store holds its own candidate. Off, on any answer.
                if rule!("genesis-conditional-create.3", s == self.id, off = true) {
                    self.go(Step::Founding, now);
                    Out::Found(self.id)
                } else {
                    // `genesis-conditional-create.5`: it drops its
                    // candidate and keeps the id the store holds. Off, it
                    // keeps its own candidate.
                    let id = rule!("genesis-conditional-create.5", s, off = self.id);
                    self.keep(now, id)
                }
            }
            (Step::Founding, In::Founded) => self.keep(now, self.id),
            (Step::Keeping, In::Kept(id)) if id == self.id => {
                self.go(Step::Open, now);
                Out::Open(id)
            }
            (Step::Looking, In::Listed(n)) if n > 0 => {
                self.go(Step::Checking, now);
                Out::Check
            }
            (Step::Checking, In::Checked(id)) => self.keep(now, id),
            (Step::Checking, In::Failed) => {
                self.go(Step::Looking, now);
                if now >= self.due {
                    self.lookup(now)
                } else {
                    Out::Nothing
                }
            }
            (_, In::Tick) => self.tick(now),
            _ => Out::Nothing,
        }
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
        (self.step == Step::Open).then_some(self.id)
    }

    /// A tick: an ask with no answer within `again_ms` goes again, and the
    /// directories are asked again once their wait is over.
    fn tick(&mut self, now: u64) -> Out {
        let again = now >= self.asked.saturating_add(self.opts.again_ms);
        let out = match self.step {
            Step::Writing if again => Out::Write(self.id),
            Step::Asking if again => Out::Create(self.id),
            Step::Keeping if again => Out::Keep(self.id),
            Step::Checking if again => Out::Check,
            Step::Looking if now >= self.due => return self.lookup(now),
            _ => return Out::Nothing,
        };
        self.asked = now;
        out
    }

    /// Moves to `step` at `now`, the step's ask going now.
    fn go(&mut self, step: Step, now: u64) {
        if self.step != step {
            self.since = now;
        }
        self.step = step;
        self.asked = now;
    }

    /// The candidate is written before the store is asked.
    fn write(&mut self, now: u64) -> Out {
        // `genesis-conditional-create.2`: the candidate is on the disk
        // before any create. Off, the store is asked at once.
        if rule!("genesis-conditional-create.2", true, off = false) {
            self.go(Step::Writing, now);
            Out::Write(self.id)
        } else {
            self.ask(now)
        }
    }

    fn ask(&mut self, now: u64) -> Out {
        self.go(Step::Asking, now);
        Out::Create(self.id)
    }

    fn keep(&mut self, now: u64, id: [u8; 16]) -> Out {
        self.id = id;
        self.go(Step::Keeping, now);
        Out::Keep(id)
    }

    fn look(&mut self, now: u64) -> Out {
        self.go(Step::Looking, now);
        self.wait = self.opts.look_ms;
        self.lookup(now)
    }

    /// Asks the directories, and sets when it asks again.
    fn lookup(&mut self, now: u64) -> Out {
        // `soft-directory.10`: asked again after a growing delay, never
        // given up. Off, it is asked once.
        self.due = rule!("soft-directory.10", now.saturating_add(self.wait), off = u64::MAX);
        self.wait = self.wait.saturating_mul(2).min(self.opts.look_most_ms);
        Out::Lookup
    }
}

/// A candidate from 16 random bytes: as drawn, unless all are zero, which
/// names no id (SHAPES 7.5 field 3); then its last byte is 1.
fn candidate(drawn: [u8; 16]) -> [u8; 16] {
    let mut c = drawn;
    if c == [0; 16] {
        c[15] = 1;
    }
    c
}

/// Whether settings name one box: each of `addresses`, every `rendezvous`
/// and every `hosts` address, has a loopback host (`localhost`, an IPv4
/// address in 127.0.0.0/8, or `::1`) or one of `own`, this machine's own
/// addresses. No address at all is one box. An address is `host:port`,
/// `[host]:port`, or a host alone, and hosts are compared whole and
/// without letter case: `BOX-A` and `box-a` are one host, `[FE80::1]:7000`
/// names `fe80::1`, and `10.0.0.30` is not `10.0.0.3`.
#[must_use]
pub fn one_box(addresses: &[&str], own: &[&str]) -> bool {
    // `genesis-conditional-create.7`: an opener founds through the store
    // only when its settings name one box. Off, every opener does.
    rule!(
        "genesis-conditional-create.7",
        addresses.iter().all(|a| {
            let h = host(a);
            loopback(h) || own.iter().any(|o| host(o).eq_ignore_ascii_case(h))
        }),
        off = true
    )
}

/// An address's host: inside its brackets, or before its one colon; a
/// text with two colons or more and no brackets is a host alone.
fn host(a: &str) -> &str {
    if let Some(rest) = a.strip_prefix('[') {
        return rest.split(']').next().unwrap_or(rest);
    }
    match a.rsplit_once(':') {
        Some((h, _)) if !h.contains(':') => h,
        _ => a,
    }
}

/// Whether a host is a loopback one.
fn loopback(h: &str) -> bool {
    h.eq_ignore_ascii_case("localhost") || h == "::1" || v4_loopback(h)
}

/// Whether a host is an IPv4 address in 127.0.0.0/8: four parts of one to
/// three digits, each at most 255, the first 127.
fn v4_loopback(h: &str) -> bool {
    let mut parts = 0u32;
    for p in h.split('.') {
        parts += 1;
        let byte = p.len() <= 3 && p.bytes().all(|b| b.is_ascii_digit()) && p.parse::<u8>().is_ok();
        if !byte || (parts == 1 && p != "127") {
            return false;
        }
    }
    parts == 4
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
    /// An entry past a batch's room: 1 MiB less the batch's head and
    /// checksum, 55 bytes (SHAPES 5.3).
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

/// One seed row: its slot, and where its record starts in the seed's
/// bytes and its length, 16 bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Row {
    slot: u16,
    /// Its record's length: a record past 4 GiB, which no batch holds, is
    /// refused at the seed's read.
    len: u32,
    start: u64,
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
    /// [`Bad::Seed`] for a record `wire`'s reader refuses,
    /// [`Bad::NotChange`] for one that is not a data change, and
    /// [`Bad::TooLarge`] for one past 4 GiB, which no batch holds.
    pub fn new(records: &'a [u8]) -> Result<Seed<'a>, Bad> {
        let mut r = Reader::new(records);
        let mut keys = Keys::new();
        let mut rows = Vec::new();
        let mut start = 0;
        while !r.is_done() {
            let rec = r.record(&mut keys).map_err(Bad::Seed)?;
            let RecordBody::Change { change, .. } = rec.body else { return Err(Bad::NotChange) };
            let len = u32::try_from(rec.bytes.len()).map_err(|_| Bad::TooLarge)?;
            rows.push(Row { slot: change.slot(SLOT_MASK), len, start });
            start += u64::from(len);
        }
        // By slot, one slot's rows in the seed's order. A seed already in
        // slot order is kept as read; any other is placed by counting each
        // slot's rows first, a walk of the rows and one of the slots.
        if rows.windows(2).any(|w| w[0].slot > w[1].slot) {
            let mut at = alloc::vec![0u64; ix(u32::from(SLOTS))];
            for w in &rows {
                at[ix(u32::from(w.slot))] += 1;
            }
            let mut before = 0;
            for n in &mut at {
                (*n, before) = (before, before + *n);
            }
            let mut placed = alloc::vec![Row { slot: 0, len: 0, start: 0 }; rows.len()];
            for w in &rows {
                let k = &mut at[ix(u32::from(w.slot))];
                placed[ix64(*k)] = *w;
                *k += 1;
            }
            rows = placed;
        }
        Ok(Seed { bytes: records, rows })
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

    /// The bytes of the records of the slots from `first`, `len` of them.
    fn share_len(&self, first: u16, len: u64) -> u64 {
        let from = self.rows.partition_point(|w| w.slot < first);
        let end = u64::from(first) + len;
        self.rows[from..].iter().take_while(|w| u64::from(w.slot) < end).map(|w| u64::from(w.len)).sum()
    }

    /// The records of the slots from `first`, `len` of them, in slot order.
    fn share(&self, first: u16, len: u64) -> impl Iterator<Item = &'a [u8]> + '_ {
        let from = self.rows.partition_point(|w| w.slot < first);
        let end = u64::from(first) + len;
        let bytes = self.bytes;
        self.rows[from..]
            .iter()
            .take_while(move |w| u64::from(w.slot) < end)
            .map(move |w| &bytes[ix64(w.start)..ix64(w.start + u64::from(w.len))])
    }
}

/// The founding's slot table for `groups` groups, 1 to 4,096, into `out`:
/// one run a group, in group order, group `g` from slot ⌊4,096·g/groups⌋,
/// so two shares differ by one slot at most. One group: no run, every
/// slot the home group's.
pub fn runs(groups: u16, out: &mut Vec<Run>) {
    out.clear();
    let n = u64::from(groups.clamp(1, SLOTS));
    if n == 1 {
        return;
    }
    let all = u64::from(SLOTS);
    for g in 0..n {
        let first = all * g / n;
        let next = all * (g + 1) / n;
        let first16 = u16::try_from(first).expect("a slot is below 4,096");
        let group = u16::try_from(g).expect("a group is below 4,096");
        out.push(Run { first: first16, len: next - first, group });
    }
}

/// The listed machine that is first voter or preferred member of the
/// fewest groups, ties to the lower peer id (`growth.5`): `listed` holds
/// each machine listed and not gone, with that count. None when none is
/// listed.
#[must_use]
pub fn first_voter(listed: &[(u64, u32)]) -> Option<u64> {
    // `growth.5`: the machine of the fewest groups. Off, the lowest peer
    // id whatever its count.
    listed.iter().min_by_key(|&&(p, load)| rule!("growth.5", (load, p), off = (0, p))).map(|&(p, _)| p)
}

/// Appends one system record to `out`, its body written into `scratch` by
/// `write` with `wire`'s writer of that body.
fn record(out: &mut Vec<u8>, scratch: &mut Vec<u8>, write: impl FnOnce(&mut Vec<u8>)) {
    scratch.clear();
    write(scratch);
    put_record(out, scratch, &[]);
}

/// Refuses an entry of `out` from `start` that passes a batch's room,
/// 1 MiB less the batch's head and checksum (`ROOM_MOST`), and takes it
/// back out.
fn fits(out: &mut Vec<u8>, start: u64) -> Result<(), Bad> {
    if len64(out) - start > ROOM_MOST {
        out.truncate(ix64(start));
        return Err(Bad::TooLarge);
    }
    Ok(())
}

/// One check of the whole founding (HEAL 2.3, "The founding check"), which
/// Node runs before an opener on one box may write a candidate or ask the
/// store: the size hint is 1 to 4,096 groups, and every group's entry fits
/// one batch's room, the home group's first entry with all its records and
/// its share's seed rows, and each other group's opening, its placement
/// record (the founder alone) and its share's seed rows. The seed's own
/// read ([`Seed::new`]) is the check's first half. It reads the sizes the
/// entries are made with, so once it has passed [`first_entry`] and
/// [`opening`] never refuse.
///
/// # Errors
/// [`Bad::Groups`] for a size hint outside 1 to 4,096, and
/// [`Bad::TooLarge`] for any group's entry past a batch's room.
pub fn check(f: &Founding<'_>, seed: &Seed<'_>) -> Result<(), Bad> {
    if f.groups == 0 || f.groups > SLOTS {
        return Err(Bad::Groups);
    }
    let mut scratch = Vec::new();
    let mut table = Vec::new();
    runs(f.groups, &mut table);
    let mut records = Vec::new();
    system(f, &table, &mut records, &mut scratch);
    let (first, len) = home_share(&table);
    if len64(&records) + seed.share_len(first, len) > ROOM_MOST {
        return Err(Bad::TooLarge);
    }
    records.clear();
    record(&mut records, &mut scratch, |b| put_placement(b, &[f.founder.peer]));
    let placement = len64(&records);
    if table.iter().skip(1).any(|r| placement + seed.share_len(r.first, r.len) > ROOM_MOST) {
        return Err(Bad::TooLarge);
    }
    Ok(())
}

/// Appends the home group's first entry to `out` (HEAL 2.3, "What the
/// founding makes"): its records, back to back, for Node to seal into one
/// batch of group 0. Gives how many records.
///
/// # Errors
/// [`Bad::Groups`] for a size hint outside 1 to 4,096, and
/// [`Bad::TooLarge`] for an entry past a batch's room. Nothing is
/// appended then. Neither comes once [`check`] has passed: after it, a
/// refusal is a kernel fault.
pub fn first_entry(f: &Founding<'_>, seed: &Seed<'_>, out: &mut Vec<u8>) -> Result<u32, Bad> {
    if f.groups == 0 || f.groups > SLOTS {
        return Err(Bad::Groups);
    }
    let start = len64(out);
    let mut scratch = Vec::new();
    let mut table = Vec::new();
    runs(f.groups, &mut table);
    let mut count = system(f, &table, out, &mut scratch);
    // The home group's share, and no seed row of another group's slots.
    let (first, len) = home_share(&table);
    for row in seed.share(first, len) {
        out.extend_from_slice(row);
        count += 1;
    }
    fits(out, start)?;
    Ok(count)
}

/// The home group's share of the slots: its run's first slot and length,
/// every slot for one group.
fn home_share(table: &[Run]) -> (u16, u64) {
    let (first, home) = table.first().map_or((0, u64::from(SLOTS)), |r| (r.first, r.len));
    // `genesis-conditional-create.4`: the home group's share alone. Off,
    // every seed row.
    (first, rule!("genesis-conditional-create.4", home, off = u64::from(SLOTS)))
}

/// Appends the first entry's system records to `out`, `table` its slot
/// table, each body written in `scratch`: the members, the settings, the
/// slot table, the version, a group record of every group and the home
/// group's placement. Gives how many.
fn system(f: &Founding<'_>, table: &[Run], out: &mut Vec<u8>, scratch: &mut Vec<u8>) -> u32 {
    let me = f.founder.peer;
    record(out, scratch, |b| put_members(b, &[f.founder]));
    record(out, scratch, |b| put_settings(b, &f.settings));
    record(out, scratch, |b| put_slot_table(b, table));
    record(out, scratch, |b| put_version(b, f.version));
    // `genesis-conditional-create.4`: a record of every group the size hint
    // asks for. Off, the home group's alone.
    let made = rule!("genesis-conditional-create.4", f.groups, off = 1);
    // The founder is the one listed machine: every group's first voter.
    let mut listed = [(me, 0u32)];
    // A group record differs from the last only by its group number, its
    // first field, while its voter is the same: so the whole record is
    // written once a voter, into `whole`, and each group's is a copy of it
    // with its number written over (`at`, its place in the record).
    let mut whole = Vec::new();
    let mut number = Vec::new();
    let mut at = 0;
    let mut written = None;
    for group in 0..made {
        let voter = first_voter(&listed).expect("the founder is listed");
        for (p, load) in &mut listed {
            if *p == voter {
                *load += 1;
            }
        }
        if written != Some(voter) {
            let voters = [voter];
            let g = GroupRecord {
                group,
                incarnation: 0,
                voters: &voters,
                learners: &[],
                leader: voter,
                placement: &voters,
                preferred: 0,
                kind: GroupKind::Founding,
                at: 0,
            };
            whole.clear();
            record(&mut whole, scratch, |b| put_group(b, &g));
            // The number follows the body's code, at the body's start.
            at = whole.len() - scratch.len() + 1;
            written = Some(voter);
        }
        number.clear();
        put_u16(&mut number, group);
        let from = out.len();
        out.extend_from_slice(&whole);
        out[from + at..from + at + number.len()].copy_from_slice(&number);
    }
    record(out, scratch, |b| put_placement(b, &[me]));
    5 + u32::from(made)
}

/// The groups other than the home group whose record is still founding's
/// (no first placement and no update yet) and names `me` its one voter:
/// the groups this server makes (`growth.5`: only the machine a record
/// names makes the group), but those whose opening `held` says the
/// journal holds. A group whose copy the journal holds with no opening
/// is listed: Node takes that copy and proposes the opening.
pub fn makes<'h, H: Fn(u16) -> Held + 'h>(home: &'h Home, me: u64, held: H) -> impl Iterator<Item = u16> + 'h {
    home.groups()
        .filter(move |(g, r)| {
            // `growth.5`: only the machine the record names makes the
            // group. Off, every copy does.
            *g != 0 && r.at == 0 && !r.placed && rule!("growth.5", matches!(r.voters, [v] if *v == me), off = true)
        })
        .map(|(g, _)| g)
        .filter(move |&g| held(g) != Held::First)
}

/// Appends group `group`'s opening entry to `out` (HEAL 2.3, "Each
/// group's opening entry"): its placement record, as its group record
/// names it, then the seed rows of its own share of slots, read from the
/// home table's runs. Gives how many records.
///
/// # Errors
/// [`Bad::Group`] for the home group, whose first entry opens its share,
/// or a group with no record; [`Bad::TooLarge`] for an entry past a
/// batch's room. Nothing is appended then. A founding [`check`] passed
/// makes openings that fit: after it, [`Bad::TooLarge`] is a kernel fault.
pub fn opening(home: &Home, group: u16, seed: &Seed<'_>, out: &mut Vec<u8>) -> Result<u32, Bad> {
    let rec = home.record(group).filter(|_| group != 0).ok_or(Bad::Group)?;
    let start = len64(out);
    let mut scratch = Vec::new();
    record(out, &mut scratch, |b| put_placement(b, rec.placement));
    let mut count = 1u32;
    // The founding's table, the only one slice 2 writes, holds one run a
    // group in group order, so a group's run is the one at its number. A
    // table that names another group there is walked whole.
    let all = home.runs();
    let own = match all.get(ix(u32::from(group))) {
        Some(r) if r.group == group => core::slice::from_ref(r),
        _ => all,
    };
    for r in own.iter().filter(|r| r.group == group) {
        // `genesis-conditional-create.8`: a group opens only its own share
        // of the slot table, and applies only its seed rows. Off, every
        // slot's.
        let (first, len) = rule!("genesis-conditional-create.8", (r.first, r.len), off = (0, u64::from(SLOTS)));
        for row in seed.share(first, len) {
            out.extend_from_slice(row);
            count += 1;
        }
    }
    fits(out, start)?;
    Ok(count)
}

/// What a frame is, for [`born`]: Node reads it from the message's verb
/// and flags.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Frame {
    /// An `APPEND` of entries, or of none (a probe).
    Entries,
    /// An `APPEND` that is a heartbeat (flag bit 0).
    Heartbeat,
    /// An `APPEND` that asks for a read index (flag bit 3): a follower's
    /// ask to its leader.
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
        match m.verb {
            Verb::Snapshot(Snapshot::Chunk { first: Some(_), .. }) => Frame::First,
            Verb::Snapshot(_) => Frame::Chunk,
            _ => Frame::Other,
        }
    }
}

/// Whether a frame for a group this server holds no copy of makes one
/// (HEAL 2.5, "How a new copy is born"): any `APPEND` a leader sends, with
/// entries or none, a heartbeat among them, or a `SNAPSHOT`'s first chunk,
/// at a term above 0, that came on a live link whose `HELLO` passed
/// (`linked`), for a resource the server announced room for (`room`). A
/// heartbeat must make one: the port stops appending to a learner it
/// probes once it has sent it entries, and only a heartbeat's answer
/// starts it again, so a first append lost on its way would leave the
/// learner unborn for good. A frame whose `incarnation` (SHAPES 7.4 field
/// 5) is below `known`, the group's as the server knows it, makes none:
/// it is a leader of an old incarnation, cut off since a recovery (2.15's
/// fence). With none known it is taken. Any other frame is dropped, and
/// counted in health.
#[must_use]
pub fn born(frame: Frame, term: u64, incarnation: u64, known: Option<u64>, linked: bool, room: bool) -> bool {
    matches!(frame, Frame::Entries | Frame::Heartbeat | Frame::First)
        && term > 0
        && known.is_none_or(|k| incarnation >= k)
        && linked
        && room
}

/// Whether a copy may vote and stand: only once its last applied config,
/// `voters` rising, names it a voter. A born copy has no config, so it
/// neither votes nor stands until one names it.
#[must_use]
pub fn votes(voters: &[u64], me: u64) -> bool {
    voters.binary_search(&me).is_ok()
}

#[cfg(test)]
mod tests {
    use super::name_hash;

    #[test]
    fn a_name_hash_is_the_same_for_the_same_project_and_name() {
        assert_eq!(name_hash("shop", "orders"), name_hash("shop", "orders"));
        assert_ne!(name_hash("shop", "orders"), name_hash("shop", "order"));
        assert_ne!(name_hash("shop", "orders"), name_hash("shopo", "rders"));
        assert_ne!(name_hash("shop", "orders")[..8], name_hash("shop", "orders")[8..]);
    }

    /// One hash's value, worked out apart from this code: FNV-1a 64 of
    /// `shop`, 0, `orders`, 0 is 0xa621_412b_e1e4_f08e, and with the last
    /// byte 1 it is 0xa621_422b_e1e4_f241; each goes low byte first.
    #[test]
    fn a_name_hash_has_the_value_the_page_gives() {
        let want = [0x8e, 0xf0, 0xe4, 0xe1, 0x2b, 0x41, 0x21, 0xa6, 0x41, 0xf2, 0xe4, 0xe1, 0x2b, 0x42, 0x21, 0xa6];
        assert_eq!(name_hash("shop", "orders"), want);
    }
}
