//! Replay of a tape (spec/RECORDER.md 2.7): a fresh Node fed one server's
//! tapes, its effects compared with the ones recorded.
//!
//! It is one function on bytes, so the runner calls it through WASM on the
//! tapes and the journal it read (`full_replay`), and a test calls it
//! natively on the world's own. For each life of the server, in order:
//! 1. a fresh Node, made as the world makes it in that life
//!    ([`crate::full::life_seed_of`], [`crate::full::members`]), and a fresh
//!    tape with the recorded tape's header and the run's `every`;
//! 2. each input event becomes the `NodeIn` it was, a fact's batches read
//!    from the journal by their pointer, and Node steps on it, with the rule
//!    the run switched off switched off again;
//! 3. after each step the bytes the replay's tape gained must be the
//!    recorded tape's next bytes: the input's event (its record), then, each
//!    `every` inputs, the digest (its effects). The first difference stops
//!    the replay and is named.
//!
//! A panic is not caught here: the crate has no `std`. Before each step the
//! replay writes where it is into four words its caller owns ([`At`]), as
//! the tape is the caller's, so after a native unwind or a WASM trap the
//! caller names the input that faulted.
//!
//! A replay of one life can also give its views
//! ([`crate::replay_hub::replay_views`]). Its line view (spec/RECORDER.md
//! 2.8) is, for each line call, what Node gave the main thread, so the
//! runner can run a method call's handler again on what the replayed kernel
//! hands up. A thread's sent view (2.10; [`replay_sent`]) is, for each
//! input, the frames Node handed out and the batches it proposed, the
//! effects a trace never stores, so the viewer can follow a write through
//! its seal, its `ANSWER` and its `DELTA`s.
//!
//! Each life's Node drives its own Raft (spec/SHELL.md 5.1), its first chain number its journal segment's; a life reads
//! the journal as that life's view (the segments of its life and those
//! before, each ended by the next one's first chain number, a crash's
//! loss), and the disk's answers on the tape (a durable mark, a boot piece,
//! a read-back) become Node's inputs again with their rows from that view.
//! The sent view then also holds what the copies did: each leader's own
//! entry, each commit index risen and each batch applied.
//!
//! The loop over one life's tape can also take (spec/SHELL.md 2.9)
//! the life's Node options from its caller ([`replay_made`]): for a real
//! dir's life, the options its `node-<k>` file holds, on the view of the
//! journal its caller reads from the dir's segments. The world's replays
//! build their own options and run the same loop, so the two cannot
//! drift. A real life's clean stop ends its tape with one more digest
//! (RECORDER 2.4), which the world's tapes never hold: the replay's own
//! stop must put the same.
//!
//! One replay of a real thread's tape (spec/SHELL.md 2.15;
//! [`replay_made_views`]) gives both of its views, and
//! [`crate::replay_hub`] makes a life's line view of its threads', for a
//! real life as for a world's.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use alloc::collections::{btree_map, BTreeMap, BTreeSet};
use kernel::flow::Dials;
use kernel::{Entry, HandTo, LogRead, Node, NodeIn, NodeOpts, NodeOut, RowBody, Tape, Threads};
use wire::file::MAGIC;
use wire::tape::{self, kind, Event, Pointer};
use wire::Reader;

use crate::full::{life_seed_of, line_call, members, raft_dials, Setting, ELECTION_MS, FRESH_MS, PROJECT, SESSION_MS};
use crate::full_journal::node_row;
use crate::full_threads::groups_of;
use crate::num::{ix64, len64};
use crate::replay_hub::{End, Parts};

/// What a replay makes each life's Node with: the run's settings, as a
/// trace's `run.txt` names them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Opts {
    /// How many members each Node has: the configuration's names
    /// (`FullConfig::names`), fewer than its machines in `wipe`.
    pub names: u32,
    /// The run's seed.
    pub seed: u64,
    /// The server whose tapes these are.
    pub server: u32,
    /// The tapes' digest spacing.
    pub every: u32,
    /// `flow`'s dials: the configuration's (`FullConfig::dials`), with the
    /// ring cap a run set, if any.
    pub dials: Dials,
    /// The rule the run switched off in the Rust half, if any.
    pub plant: Option<&'static str>,
    /// How the run's servers laid their groups on kernel threads
    /// (spec/SHELL.md 2.15).
    pub setting: Setting,
    /// The configuration's `ping.ms`, if it sets one (`FullConfig::ping_ms`).
    pub ping_ms: Option<u64>,
}

/// Where a replay is, written before each step: the life, with its kernel
/// thread's number above bit 32, the input
/// (counted from 1, as a digest counts them), the event (counted from 0
/// after the header) and its kind. The caller owns it, so a panic leaves
/// it readable.
pub type At = [u64; 4];

/// One life's view of the journal's rows, by chain number: `rows[c - 1]`,
/// each a whole row's bytes, its head and its body.
pub(crate) type Rows<'j> = Vec<&'j [u8]>;

/// The journal's segments, one a life, in order: each its life, its first
/// chain number and its rows' bytes.
pub(crate) type Segs<'j> = Vec<(u64, u64, Rows<'j>)>;

/// Replays one server's tapes, life `first` first (1 for a whole trace),
/// each thread's tape of a life alone, thread 0's first, against its
/// stand-in journal. Gives the inputs replayed when every one replays the
/// same.
///
/// # Errors
/// The first difference, in words, naming the life, and the thread when it
/// is not thread 0: `differs at input <n>
/// (event <e>, kind <k>): its record`, `: its effects`, or `: no digest
/// after it on the tape, and the replay went on`; or what does not read.
///
/// # Panics
/// Where Node panics: a fault. `at` then says where.
pub fn replay_server(
    o: &Opts,
    first: u32,
    (lives, ids): (&[Vec<&[u8]>], &[&str]),
    journal: &[u8],
    at: &mut At,
) -> Result<u64, String> {
    assert!(o.every > 0 && first > 0, "replay: every is 1 or more, and lives count from 1");
    assert!(ids.len() == lives.len(), "replay: each life's tapes come with its ids");
    let segs = read_segments(journal)?;
    let mut inputs = 0;
    for ((life, threads), ids) in (first..).zip(lives).zip(ids) {
        let rows = rows_of(&segs, life).map_err(|e| format!("life {life}: {e}"))?;
        for (thread, t) in (0u32..).zip(threads) {
            inputs += replay_life(o, (life, thread), (t, ids), (&rows.0, rows.1), at, Views::default())
                .map_err(|e| said(life, thread, &e))?;
        }
    }
    Ok(inputs)
}

/// A difference found in a life, on a thread.
pub(crate) fn said(life: u32, thread: u32, what: &str) -> String {
    if thread == 0 {
        format!("life {life}: {what}")
    } else {
        format!("life {life} thread {thread}: {what}")
    }
}

/// A sent view's record of a frame: `u8` 1, the input's `u32` number, the
/// link `u32`, then the frame's `u32` length and its bytes.
pub const SENT_FRAME: u8 = 1;

/// A sent view's record of a batch proposed: `u8` 2, the input's `u32`
/// number, the resource id's 16 bytes, the group `u16`, then the batch's
/// `u32` length and its bytes.
pub const SENT_BATCH: u8 = 2;

/// A sent view's record of a leader's own entry: `u8` 3, the input's `u32`
/// number, the resource id's 16 bytes, the group `u16`, the index `u64`.
pub const SENT_APPENDED: u8 = 3;

/// A sent view's record of a copy's commit index risen: laid out as
/// [`SENT_APPENDED`], the index the new commit index.
pub const SENT_COMMITTED: u8 = 4;

/// A sent view's record of an entry with a batch a copy applied: laid out
/// as [`SENT_APPENDED`], then the batch's `u32` length and its bytes, as
/// the life's view of the journal holds them.
pub const SENT_APPLY: u8 = 5;

/// A sent view's record, under `group`, of a hand-off Node made for another
/// thread: `u8` 6, the input's `u32` number, where it goes (`u8`: 0 `io`, 1
/// a group's thread, 2 every thread but the resource's two), the resource
/// number `u64` and the group `u16` (0 and 0 for `io`), then the hand-off's
/// `u32` length and its body, its form first (tape kind 23).
pub const SENT_HAND: u8 = 6;

/// Replays one thread's tape of one life, as [`replay_server`] does, and
/// puts its sent view into `view`: for each input, in the tape's order,
/// each frame Node handed out ([`SENT_FRAME`]), then each batch it proposed
/// to a group's Raft ([`SENT_BATCH`]), then each hand-off it made
/// ([`SENT_HAND`]). Node proposes to its own copies within the step, so a
/// batch proposed is one a copy wrote as its leader's own entry, in a term
/// this life's copy led, each followed by its [`SENT_APPENDED`]; then, for
/// each copy in the order of its group, its commit index if it rose
/// ([`SENT_COMMITTED`]) and each entry with a batch it applied
/// ([`SENT_APPLY`]), read from Node's view of its copies after the step
/// (spec/SHELL.md 5.1). Numbers are little-endian. Gives the inputs
/// replayed when the life replays the same.
///
/// # Errors
/// As [`replay_server`]'s, for this life.
///
/// # Panics
/// Where Node panics: a fault. `at` then says where.
pub fn replay_sent(
    o: &Opts,
    (life, thread): (u32, u32),
    tape: (&[u8], &str),
    journal: &[u8],
    at: &mut At,
    view: &mut Vec<u8>,
) -> Result<u64, String> {
    assert!(o.every > 0 && life > 0, "replay: every is 1 or more, and lives count from 1");
    let rows = rows_of(&read_segments(journal)?, life).map_err(|e| format!("life {life}: {e}"))?;
    view.clear();
    replay_life(o, (life, thread), tape, (&rows.0, rows.1), at, Views { sent: Some(view), ..Views::default() })
        .map_err(|e| said(life, thread, &e))
}

/// The views one replay of a thread's tape fills as it goes, each when
/// asked for.
#[derive(Default)]
pub(crate) struct Views<'v> {
    /// R7's sent view ([`replay_sent`]).
    pub(crate) sent: Option<&'v mut Vec<u8>>,
    /// The thread's side of the line's calls.
    pub(crate) line: Option<Calls<'v>>,
    /// A real life's: where its tape ends when it is ahead of its journal
    /// ([`Viewed::ahead`]). A world's journal holds every row its tapes
    /// name, so there one that is missing differs.
    pub(crate) ahead: Option<&'v mut Option<u64>>,
}

/// A thread's side of the line's calls.
pub(crate) enum Calls<'v> {
    /// Of a server's one thread: the line view whole ([`crate::replay_hub::replay_views`]).
    View(&'v mut Vec<u8>),
    /// Of one thread of several: what its steps gave the line's hub
    /// ([`crate::replay_hub`]).
    Parts(&'v mut Parts),
}

/// The journal's segments, one a life, each read strictly as rows. The
/// batches are not read: a fault seed holds a bad batch on purpose.
pub(crate) fn read_segments(journal: &[u8]) -> Result<Segs<'_>, String> {
    let mut r = Reader::new(journal);
    let mut segs = Vec::new();
    while !r.is_done() {
        let at = len64(journal) - r.left();
        let seg =
            r.journal_segment().map_err(|b| format!("the journal's segment at byte {at} does not read: {b:?}"))?;
        let mut rows = Vec::new();
        while r.rest().first().is_some_and(|&b| b != MAGIC[0]) {
            let at = len64(journal) - r.left();
            let rest = r.rest();
            r.log_row().map_err(|b| format!("the journal's row at byte {at} does not read: {b:?}"))?;
            rows.push(&rest[..rest.len() - ix64(r.left())]);
        }
        segs.push((seg.header.epoch, seg.first, rows));
    }
    Ok(segs)
}

/// Life `life`'s view of the journal: the segments of its life and the
/// lives before, in order, each ending the one before it at its first chain
/// number (a crash's loss; spec/SHELL.md 5.1). Gives the view and the
/// life's first chain number, its segment's.
pub(crate) fn rows_of<'j>(segs: &Segs<'j>, life: u32) -> Result<(Rows<'j>, u64), String> {
    let mut rows: Rows<'j> = Vec::new();
    let mut own = None;
    for (epoch, first, seg) in segs.iter().filter(|s| s.0 <= u64::from(life)) {
        if *first == 0 || *first > len64(&rows) + 1 {
            return Err(format!("the journal's segment of life {epoch} begins at chain {first}, past its next"));
        }
        rows.truncate(ix64(first - 1));
        rows.extend_from_slice(seg);
        if *epoch == u64::from(life) {
            own = Some(*first);
        }
    }
    let first = own.ok_or_else(|| String::from("the journal holds no segment of this life"))?;
    Ok((rows, first))
}

/// A row's batch: an entry's, empty for an entry with none; none for a row
/// of another kind.
fn batch_of(raw: &[u8]) -> Option<&[u8]> {
    Some(Reader::new(raw).log_row().ok()?.entry()?.batch.unwrap_or_default())
}

/// The whole row at chain `c` of a life's view.
fn row_at<'j>(rows: &[&'j [u8]], c: u64, n: u64) -> Result<&'j [u8], String> {
    c.checked_sub(1)
        .and_then(|k| rows.get(ix64(k)).copied())
        .ok_or_else(|| format!("input {n} names chain {c}, which the journal does not hold"))
}

/// The batches of the rows a pointer names, each `row`'s, in order.
fn named<'j>(p: Pointer, row: impl Fn(u64) -> Result<&'j [u8], String>, n: u64) -> Result<Vec<&'j [u8]>, String> {
    (p.first..p.first.saturating_add(p.count))
        .map(|c| batch_of(row(c)?).ok_or_else(|| format!("input {n} names row {c}, not an entry")))
        .collect()
}

/// What [`replay_made`] makes a life's Node with: the options the life's
/// own Node was made with, the tape's digest spacing, the rule the life's
/// run switched off, if any, and how its own row numbers name the
/// journal's rows.
#[derive(Clone, Copy, Debug)]
pub struct Made<'a> {
    /// Node's options, as the life made its Node.
    pub opts: NodeOpts<'a>,
    /// The tape's digest spacing.
    pub every: u32,
    /// The rule the run switched off, if any.
    pub plant: Option<&'static str>,
    /// How the Node's own row numbers name the journal's rows.
    pub own: Own<'a>,
    /// For a real life: the rows its root's tables hold ([`Taken`]). None
    /// for a world's life, whose restores and read-backs name the rows of
    /// its view by their chain numbers.
    pub taken: Option<Taken<'a>>,
}

/// The rows of a real root's tables a life may have read, each group's
/// apart, in the order the newest `start` names them (spec/DISK.md 2.3
/// step 2): each its chain number when it is the life's own, else 0; its
/// number in a read-back or a log read (step 5), which rise; and its whole
/// bytes. A restore numbers a group's rows from 1 in this order: a take only
/// adds ranges after those it found, so what a life read of a group at any
/// time is the first of these; or, of a restore that loaded a saved rows
/// file (2.7), of those past its mark. Beside them each such file of the
/// group's.
pub type Taken<'a> = &'a [(tape::Group, Vec<(u64, u64, &'a [u8])>, Vec<Saves<'a>>)];

/// A saved rows file (spec/DISK.md 2.7), by its hold's number, its word and
/// its index; how many of the group's rows lie before the first past its
/// mark; and its bytes.
pub type Saves<'a> = ((u64, u64, u64), u64, &'a [u8]);

/// Group `g`'s rows of [`Taken`].
fn taken_of<'j>(taken: Taken<'j>, g: tape::Group) -> &'j [(u64, u64, &'j [u8])] {
    taken.iter().find(|t| t.0 == g).map_or(&[], |t| &t.1)
}

/// The rows of `g` a real life's restore numbers from 1, past the first
/// `skip` and before the first of its own past chain number `last`.
fn numbered<'j>(taken: Taken<'j>, g: tape::Group, skip: u64, last: u64) -> impl Iterator<Item = &'j [u8]> {
    taken_of(taken, g).iter().skip(ix64(skip)).take_while(move |r| r.0 <= last).map(|r| r.2)
}

/// `g`'s saved rows file `file`, as [`Saves`].
fn saved_of<'j>(taken: Taken<'j>, g: tape::Group, file: (u64, u64, u64), n: u64) -> Result<Saves<'j>, String> {
    let of = taken.iter().find(|t| t.0 == g).and_then(|t| t.2.iter().find(|s| s.0 == file));
    of.copied().ok_or_else(|| format!("input {n} loads saved rows the root does not hold: {file:?}"))
}

/// The whole row of `g` a real life's read-back or log read numbers `c`.
fn read_row<'j>(taken: Taken<'j>, g: tape::Group, c: u64, n: u64) -> Result<&'j [u8], String> {
    let of = taken_of(taken, g);
    let k = of.binary_search_by_key(&c, |r| r.1);
    k.map(|k| of[k].2).map_err(|_| format!("input {n} reads row {c}, which no `start` names"))
}

/// How a replayed Node's own row numbers name the rows of the life's view
/// of the journal (spec/SHELL.md 2.15). No byte holds it: it follows from
/// the thread's setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Own<'a> {
    /// Under `one`: own row n is chain n.
    Chain,
    /// Under every other setting: own row n is the n-th row of `groups`
    /// from chain `first`, the life's first, since a group's rows in a life
    /// are all its thread's. A restore's piece holds the group's rows in its
    /// range. The front's thread holds no group.
    Groups {
        /// The groups the thread's Node held in the life.
        groups: &'a [tape::Group],
        /// The life's first chain number.
        first: u64,
    },
}

/// The map of [`Own`]: for `Own::Groups`, the chain number of each of the
/// thread's own rows, from 1, read from the life's view.
struct Map<'a> {
    own: Own<'a>,
    chains: Vec<u64>,
}

impl<'a> Map<'a> {
    fn new(own: Own<'a>, rows: &[&[u8]]) -> Map<'a> {
        let first = match own {
            Own::Chain => None,
            Own::Groups { first, .. } => Some(first),
        };
        let mut map = Map { own, chains: Vec::new() };
        if let Some(first) = first {
            for (c, raw) in (1u64..).zip(rows).skip(ix64(first.saturating_sub(1))) {
                if map.holds(raw) {
                    map.chains.push(c);
                }
            }
        }
        map
    }

    /// The chain number of own row `n`.
    fn chain(&self, n: u64) -> Option<u64> {
        match self.own {
            Own::Chain => Some(n),
            Own::Groups { .. } => n.checked_sub(1).and_then(|k| self.chains.get(ix64(k)).copied()),
        }
    }

    /// Whether own row `n` is past the last the life's view holds, `rows`
    /// rows in all.
    fn past(&self, n: u64, rows: u64) -> bool {
        n > if self.own == Own::Chain { rows } else { len64(&self.chains) }
    }

    /// Whether a row is the thread's.
    fn holds(&self, raw: &[u8]) -> bool {
        self.own == Own::Chain || Reader::new(raw).log_row().is_ok_and(|r| self.of(&r.group))
    }

    /// Whether the thread holds group `g`.
    fn of(&self, g: &tape::Group) -> bool {
        match self.own {
            Own::Chain => true,
            Own::Groups { groups, .. } => groups.contains(g),
        }
    }
}

/// Replays one life's tape, life `life`, with a Node made as `made` says,
/// on the life's view of the journal: `rows[c - 1]` the whole row of chain
/// `c`, its head and its body (spec/SHELL.md 2.9). The world's replays run
/// the same loop. Gives the inputs replayed when the life replays the same.
///
/// # Errors
/// As [`replay_server`]'s, for this life, its life not named.
///
/// # Panics
/// Where Node panics: a fault. `at` then says where.
pub fn replay_made(made: &Made<'_>, life: u32, tape: &[u8], rows: &[&[u8]], at: &mut At) -> Result<u64, String> {
    assert!(made.every > 0 && life > 0, "replay: every is 1 or more, and lives count from 1");
    replay_with(made, u64::from(life), tape, rows, at, Views::default())
}

/// What one replay of a thread's tape gives beside its inputs
/// ([`replay_made_views`]).
#[derive(Debug, Default)]
pub struct Viewed {
    /// Its sent view, as [`replay_sent`] puts a world thread's.
    pub sent: Vec<u8>,
    /// Where the tape ends before its last byte: the place of its first
    /// event that names a row of the thread's past the last its journal
    /// holds. A hard kill leaves such a tape, since the tape writer and the
    /// journal thread do not wait for each other (spec/SHELL.md 2.9); only
    /// a tape with no clean stop's digest last, and no durable mark past
    /// that row, ends so.
    pub ahead: Option<u64>,
    /// Its side of the line's calls: the line view under `one`, else what
    /// [`crate::replay_hub::line_view`] makes the life's of.
    pub(crate) line: Vec<u8>,
    pub(crate) parts: Parts,
}

/// [`replay_made`] with both of the thread's views put into `seen` as it
/// goes, so a real life's thread is replayed once (spec/SHELL.md 2.15).
///
/// # Errors
/// As [`replay_made`]'s.
///
/// # Panics
/// Where Node panics: a fault. `at` then says where.
pub fn replay_made_views(
    made: &Made<'_>,
    life: u32,
    tape: &[u8],
    rows: &[&[u8]],
    at: &mut At,
    seen: &mut Viewed,
) -> Result<u64, String> {
    assert!(made.every > 0 && life > 0, "replay: every is 1 or more, and lives count from 1");
    let line = match made.opts.threads {
        Threads::One => Calls::View(&mut seen.line),
        Threads::Group { .. } => Calls::Parts(&mut seen.parts),
    };
    replay_with(
        made,
        u64::from(life),
        tape,
        rows,
        at,
        Views { sent: Some(&mut seen.sent), line: Some(line), ahead: Some(&mut seen.ahead) },
    )
}

/// One thread's replay of one life in the world, its tape and the life's
/// ids as text ([`crate::full_found::ids_text`]), which its front takes,
/// on the life's view of the journal and its first chain number, its views
/// put into `views` as asked: its Node made as the world made it. Gives its
/// inputs.
pub(crate) fn replay_life(
    o: &Opts,
    (life, thread): (u32, u32),
    (t, ids): (&[u8], &str),
    (rows, first): (&Rows<'_>, u64),
    at: &mut At,
    views: Views<'_>,
) -> Result<u64, String> {
    let (_, seed) = life_seed_of(o.seed, o.server, life);
    let cluster = members(o.names);
    let disks = crate::full::disks(o.names);
    // The name the world made the life's Node under, as its tape's header
    // says: a machine that took a wiped one's place runs under its name.
    let member = Reader::new(t).tape_header().map_err(|e| format!("the tape does not read at byte 0: {e:?}"))?.member;
    // The life's first chain number is its segment's.
    let raft = raft_dials(first, o.setting, o.ping_ms);
    let ids = if thread == 0 { crate::full_found::read_ids(ids)? } else { Vec::new() };
    let ids = crate::full_found::known(&ids);
    let opts = NodeOpts {
        project: PROJECT,
        member,
        disk: crate::full::disk_id(o.server),
        seed,
        index_key: kernel::index::Key::FIXED,
        members: &cluster,
        disks: &disks,
        dials: o.dials,
        fresh_ms: FRESH_MS,
        session_ms: SESSION_MS,
        election_ms: ELECTION_MS,
        consensus: raft,
        threads: o.setting.of(thread),
        ids: &ids,
        // The world's machines are one box (spec/HEAL.md 2.3).
        one_box: true,
    };
    let groups = groups_of(t);
    let own = if o.setting == Setting::One { Own::Chain } else { Own::Groups { groups: &groups, first } };
    let who = u64::from(life) | u64::from(thread) << 32;
    replay_with(&Made { opts, every: o.every, plant: o.plant, own, taken: None }, who, t, rows, at, views)
}

/// The loop over one life's tape, with a Node made as `made` says; `who` is
/// [`At`]'s first word.
fn replay_with(
    made: &Made<'_>,
    who: u64,
    t: &[u8],
    rows: &[&[u8]],
    at: &mut At,
    mut views: Views<'_>,
) -> Result<u64, String> {
    let read = tape::read(t).map_err(|e| format!("the tape does not read at byte {}: {:?}", e.at, e.why))?;
    if read.torn != 0 {
        return Err(format!("the tape ends in a torn event of {} bytes", read.torn));
    }
    let mut node = Node::new(&made.opts);
    let mut mine = Tape::new(&read.header, made.every);
    let mut out = NodeOut::default();
    // A take's or a read's buffer: it only grows, as the world's does.
    let mut room: Vec<u8> = Vec::new();
    let mut cut: Vec<(u16, u64)> = Vec::new();
    // A boot piece's rows, a read-back's entries and their chain numbers,
    // and what the sent view has seen of the copies.
    let mut boot: Vec<kernel::Row>;
    let mut back: Vec<Entry<'_>>;
    let mut chains: Vec<u64> = Vec::new();
    // A frame in its pointer form, put back whole from the life's view.
    let mut whole: Vec<u8> = Vec::new();
    let mut copies = Copies::default();
    // A real life's restores asked and not yet answered whole, and the rows
    // of each answered in part, by the group its pieces name, numbered from
    // 1 ([`Taken`]).
    let mut asked: Vec<kernel::Restore> = Vec::new();
    let mut restoring: BTreeMap<tape::Group, Vec<&[u8]>> = BTreeMap::new();
    // The groups whose saved rows a restore under way loaded, each with how
    // many of its rows it leaves out.
    let mut loaded: Vec<(tape::Group, u64)> = Vec::new();
    let map = Map::new(made.own, rows);
    if views.sent.is_some() {
        copies.index(rows, &map);
    }
    match made.plant {
        Some(id) => rule::switch_off(id),
        None => rule::switch_all_on(),
    }
    let (mut n, mut e) = (0u64, 0u64);
    // Whether the tape stands behind a digest at its spacing, but for what
    // calls gave.
    let mut spaced = false;
    loop {
        let pos = mine.buf.len();
        let Some(rest) = t.get(pos..).filter(|r| !r.is_empty()) else { return Ok(n) };
        let mut r = Reader::new(rest);
        let ev = r.tape_event().map_err(|b| format!("event {e} does not read: {b:?}"))?;
        let span = rest.len() - ix64(r.left());
        let k = rest[0];
        if let Event::Digest { .. } = ev {
            // A clean stop's last digest (RECORDER 2.4), the tape's last
            // event, which a real life's tape ends with: the replay's own
            // stop must put the same.
            if span == rest.len() {
                mine.stop();
                if mine.buf.get(pos..) == Some(rest) {
                    views.end(End::Stopped);
                    return Ok(n);
                }
            }
            return Err(format!("differs at input {n} (event {e}, kind {}): its effects", kind::DIGEST));
        }
        // Kind 27: the next step's seal held, as the life held it (spec/
        // SHELL.md 2.2). It is no input of its own.
        if let Event::Held = ev {
            node.hold(&mut mine);
            if mine.buf.get(pos..) != rest.get(..span) {
                return Err(format!("differs at event {e} (kind {}): its record", kind::HELD));
            }
            e += 1;
            continue;
        }
        // Kind 30: no input either. The hub's replay makes it again.
        if let Event::Gave { bytes, .. } = ev {
            mine.buf.extend_from_slice(&rest[..span]);
            if let Some(Calls::Parts(p)) = views.line.as_mut() {
                p.gave(bytes.is_some(), &rest[..span]);
            }
            if spaced && rest.len() == span {
                views.end(End::Spaced);
            }
            e += 1;
            continue;
        }
        (n, spaced) = (n + 1, false);
        let input = match ev {
            Event::Frame { link, frame } => NodeIn::Frame { link, bytes: frame },
            // Kind 1's pointer form (R12): each batch put back from the row
            // the list names, as the life's view holds it.
            Event::Pointed { link, rows: list, frame, .. } => {
                if views.ahead(&map, list, len64(rows), (t, rest), made.every) {
                    return Ok(n - 1);
                }
                whole.clear();
                let batch = |o: u64| map.chain(o).and_then(|c| row_at(rows, c, n).ok()).and_then(batch_of);
                tape::put_back(frame, list, batch, &mut whole)
                    .map_err(|b| format!("input {n}: a frame's pointer form does not put back whole: {b:?}"))?;
                NodeIn::Frame { link, bytes: &whole }
            }
            // Kind 25's: the same of the messages the thread took.
            Event::PartPointed { link, list: places, of, rows: list, part, .. } => {
                if views.ahead(&map, list, len64(rows), (t, rest), made.every) {
                    return Ok(n - 1);
                }
                whole.clear();
                let batch = |o: u64| map.chain(o).and_then(|c| row_at(rows, c, n).ok()).and_then(batch_of);
                tape::put_back(part, list, batch, &mut whole)
                    .map_err(|b| format!("input {n}: a part's pointer form does not put back whole: {b:?}"))?;
                NodeIn::Taken { link, list: places, of, part: &whole }
            }
            Event::Tick { steady_ns, wall_ms } => NodeIn::Tick { steady_ns, wall_ms },
            Event::LinkUp { link, hello } => NodeIn::LinkUp { link, hello },
            Event::LinkDown { link } => NodeIn::LinkDown { link },
            Event::Sent { link, count } => NodeIn::Sent { link, count },
            // Kinds 23 to 25, a thread a group's (spec/SHELL.md 2.15).
            Event::Hand(h) => NodeIn::Hand(h),
            Event::Called { call, input, threads } => NodeIn::Called { call, input, threads },
            Event::Part { link, list, of, part } => NodeIn::Taken { link, list, of, part },
            Event::LogFrom { link, sub, first, cut: c } => {
                cut.clear();
                cut.extend(tape::cut(c));
                NodeIn::Log { link, sub, read: LogRead::From { first, cut: &cut } }
            }
            Event::Past { link, sub, index, entry } => {
                let batch = match made.taken {
                    Some(t) => {
                        // The feed names the group whose rows it numbers.
                        let f = node.feeds().find(|f| (f.link, f.sub) == (link, sub));
                        let g = f.and_then(|f| Some(tape::Group { resource: node.id(f.resource)?, group: f.group }));
                        let g = g.ok_or_else(|| format!("input {n}: a log read no feed waits for"))?;
                        named(entry, |c| read_row(t, g, c, n), n)?
                    }
                    None => named(entry, |c| row_at(rows, c, n), n)?,
                };
                let batch = batch.first().copied().unwrap_or_default();
                NodeIn::Log { link, sub, read: LogRead::Past { index, batch, chain: entry.first } }
            }
            // The disk's answers (spec/SHELL.md 5.1), their rows read from
            // the life's view.
            Event::Fsync { durable } => NodeIn::Durable { chain: durable },
            Event::Store { resource, form, id } => NodeIn::Store { resource, form, id },
            Event::Free { free, written, reserve, threads, room } => {
                NodeIn::Free { free, written, reserve, threads, room }
            }
            Event::Boot { group: of, first, last, end } => {
                // Under `group`, the piece holds the thread's group's rows
                // in its range alone. A real life's numbers its restore's
                // rows from 1 ([`Taken`]).
                let mut taken = Vec::new();
                if let Some(t) = made.taken {
                    if let btree_map::Entry::Vacant(first) = restoring.entry(of) {
                        let r = asked.iter().position(|r| r.named() == of);
                        let r = r.map(|k| asked.remove(k));
                        let r = r.ok_or_else(|| format!("input {n}: a boot piece no restore asked"))?;
                        let groups = r.group.map_or([Some(0), Some(1)], |g| [Some(g), None]);
                        let g = |k| tape::Group { resource: r.resource, group: k };
                        // Both groups' rows, one's after the other's, end where
                        // they did then: under `one`, which numbers by chain.
                        let last = if r.group.is_none() { r.last } else { u64::MAX };
                        let all = groups.into_iter().flatten().flat_map(|k| {
                            let skip = loaded.iter().position(|(of, _)| *of == g(k)).map_or(0, |k| loaded.remove(k).1);
                            numbered(t, g(k), skip, last)
                        });
                        first.insert(all.collect());
                    }
                    let all = restoring.get(&of).map(Vec::as_slice).unwrap_or_default();
                    for (c, raw) in (first..=last).zip(all.get(ix64(first.saturating_sub(1))..).unwrap_or_default()) {
                        let row = node_row(raw).ok_or_else(|| format!("input {n}: row {c} does not read"))?;
                        taken.push(kernel::Row { chain: c, ..row });
                    }
                    if end == tape::Ends::Last {
                        restoring.remove(&of);
                    }
                } else {
                    for c in first..=last {
                        let raw = row_at(rows, c, n)?;
                        if map.holds(raw) {
                            taken.push(node_row(raw).ok_or_else(|| format!("input {n}: chain {c} does not read"))?);
                        }
                    }
                }
                boot = taken;
                NodeIn::Boot { group: of, first, last, end, rows: &boot }
            }
            Event::Save { group, begins } => NodeIn::Save { group, begins },
            Event::Load { group, file, part, at, len } => {
                let t = made.taken.ok_or_else(|| format!("input {n} loads saved rows in a world with none"))?;
                let (_, skip, bytes) = saved_of(t, group, file, n)?;
                if loaded.iter().all(|(g, _)| *g != group) {
                    loaded.push((group, skip));
                }
                let run = bytes.get(ix64(at)..ix64(at.saturating_add(len)));
                let bytes = run.ok_or_else(|| format!("input {n} loads bytes past the end of {file:?}"))?;
                NodeIn::Load { group, file, part, at, bytes }
            }
            Event::Back { group, first, rows: list, .. } => {
                chains.clear();
                chains.extend(tape::chains(list));
                let row = |c| made.taken.map_or_else(|| row_at(rows, c, n), |t| read_row(t, group, c, n));
                back = chains.iter().map(|&c| entry_of(row(c)?, c, n)).collect::<Result<_, _>>()?;
                NodeIn::Back { group, first, entries: &back, chains: &chains }
            }
            line => NodeIn::Line(
                line_call(&line, &mut room)
                    .ok_or_else(|| format!("input {n} (event {e}) is of kind {k}, which no tape of slice 1 holds"))?,
            ),
        };
        *at = [who, n, e, u64::from(k)];
        node.step(input, &mut mine, &mut out);
        if made.taken.is_some() {
            asked.extend(out.restores.iter().cloned());
        }
        match views.line.as_mut() {
            Some(Calls::View(v)) => line_record(v, k, n, out.line, &room),
            Some(Calls::Parts(p)) => p.stepped(&ev, &rest[..span], n, &out, &room),
            None => {}
        }
        if let Some(v) = views.sent.as_mut() {
            sent_records(v, n, &out);
            copies.records(v, n, &out, &node, rows);
        }
        let gained = &mine.buf[pos..];
        let said = || format!("differs at input {n} (event {e}, kind {k})");
        if gained.get(..span) != rest.get(..span) {
            return Err(said() + ": its record");
        }
        let effects = &gained[span..];
        if !effects.is_empty() {
            match rest.get(span..span + effects.len()) {
                Some(want) if want == effects => {
                    (e, spaced) = (e + 1, true);
                    if rest.len() == span + effects.len() {
                        views.end(End::Spaced);
                    }
                }
                _ if rest.len() == span => {
                    return Err(said() + ": no digest after it on the tape, and the replay went on");
                }
                _ => return Err(said() + ": its effects"),
            }
        }
        e += 1;
    }
}

impl Views<'_> {
    /// Whether a real life's tape `t` ends here, before its bytes `rest`,
    /// ahead of its journal: the event names, in `list`, an own row past
    /// the last of the view's `held` rows, and nothing in `rest` says the
    /// journal had that row ([`had`]). Whether a digest at its spacing says
    /// so hangs on the life's other tapes, and is the hub's to judge
    /// ([`End::Ahead`]); in a life of one thread it does.
    fn ahead(&mut self, map: &Map<'_>, list: &[u8], held: u64, (t, rest): (&[u8], &[u8]), every: u32) -> bool {
        let Some(at) = self.ahead.as_deref_mut() else { return false };
        if !tape::chains(list).any(|o| map.past(o, held)) {
            return false;
        }
        match (had(rest, |o| map.past(o, held), every), self.line.as_mut()) {
            (Had::Not, _) => {}
            (Had::Spaced, Some(Calls::Parts(p))) => p.end = End::Ahead,
            _ => return false,
        }
        *at = Some(len64(t) - len64(rest));
        true
    }

    /// The tape ends with a digest.
    fn end(&mut self, end: End) {
        if let Some(Calls::Parts(p)) = self.line.as_mut() {
            p.end = end;
        }
    }
}

/// What the rest of a tape says of a row the life's view of the journal
/// lacks.
enum Had {
    /// Nothing.
    Not,
    /// The journal had it, unless the kill came right behind a digest: the
    /// tape ends with one at its spacing.
    Spaced,
    /// The journal had it.
    Row,
}

/// Whether the rest of a tape says that its journal had a row the life's
/// view lacks, one that is `past` its last: a digest last, a clean stop's,
/// which writes every row first; or a durable mark at such a row, which
/// follows its flush. The steps put a digest every `every` inputs, so one
/// there may be theirs ([`Had::Spaced`]).
fn had(events: &[u8], past: impl Fn(u64) -> bool, every: u32) -> Had {
    let (mut r, mut said) = (Reader::new(events), Had::Not);
    while !r.is_done() {
        said = match r.tape_event() {
            Err(_) => return Had::Not,
            Ok(Event::Fsync { durable }) if past(durable) => return Had::Row,
            Ok(Event::Digest { inputs, .. }) if inputs.is_multiple_of(u64::from(every)) => Had::Spaced,
            Ok(Event::Digest { .. }) => Had::Row,
            Ok(Event::Gave { .. }) => said,
            Ok(_) => Had::Not,
        };
    }
    said
}

/// One record of a line view (see [`crate::replay_hub::replay_views`]), for an input of kind
/// `k`, number `n`, that gave `line`: nothing for an input not a line call.
pub(crate) fn line_record(view: &mut Vec<u8>, k: u8, n: u64, line: u64, room: &[u8]) {
    if tape::kind_call(k).is_none_or(|n| n == wire::line::call::HEALTH) {
        return;
    }
    view.push(k);
    view.extend_from_slice(&u32::try_from(n).expect("a life's inputs fit 32 bits").to_le_bytes());
    view.extend_from_slice(&line.to_le_bytes());
    if matches!(k, kind::TAKE | kind::READ | kind::STEP) {
        view.extend_from_slice(room.get(..ix64(line)).expect("a call gave no more than its room"));
    }
}

/// The records of a sent view (see [`replay_sent`]) for input `n`: each
/// frame Node handed out, then each batch it proposed, then each hand-off
/// it made.
fn sent_records(view: &mut Vec<u8>, n: u64, out: &NodeOut) {
    let n = u32::try_from(n).expect("a life's inputs fit 32 bits").to_le_bytes();
    let bytes = |view: &mut Vec<u8>, b: &[u8]| {
        view.extend_from_slice(&u32::try_from(b.len()).expect("a frame or a batch fits 32 bits").to_le_bytes());
        view.extend_from_slice(b);
    };
    for (link, frame) in &out.frames {
        view.push(SENT_FRAME);
        view.extend_from_slice(&n);
        view.extend_from_slice(&link.to_le_bytes());
        bytes(view, frame);
    }
    for (resource, group, batch) in &out.proposals {
        view.push(SENT_BATCH);
        view.extend_from_slice(&n);
        view.extend_from_slice(resource);
        view.extend_from_slice(&group.to_le_bytes());
        bytes(view, batch);
    }
    for (to, body) in &out.hands {
        let (to, resource, group) = match *to {
            HandTo::Io => (0u8, 0, 0),
            HandTo::Group { resource, group } => (1, resource, group),
            HandTo::Others { resource, group } => (2, resource, group),
        };
        view.push(SENT_HAND);
        view.extend_from_slice(&n);
        view.push(to);
        view.extend_from_slice(&resource.to_le_bytes());
        view.extend_from_slice(&group.to_le_bytes());
        bytes(view, body);
    }
}

/// An entry row as a read-back's entry: a member change's with no bytes, as
/// `io`'s reader gives it.
fn entry_of(raw: &[u8], c: u64, n: u64) -> Result<Entry<'_>, String> {
    use wire::rows::Body;
    let row = Reader::new(raw).log_row().map_err(|b| format!("input {n}: row {c}: {b:?}"))?;
    match row.any_body() {
        Some(Body::Entry(e)) => Ok(Entry { index: e.index, term: e.term, data: e.batch.unwrap_or_default() }),
        Some(Body::Member { index, term, .. }) => Ok(Entry { index, term, data: &[] }),
        _ => Err(format!("input {n} names row {c}, not an entry")),
    }
}

/// A copy's key: its resource id and group.
type Key = ([u8; 16], u16);

/// What a sent view has seen of a life's copies.
#[derive(Debug, Default)]
struct Copies {
    /// Each group and term a copy of the life led.
    led: BTreeSet<(Key, u64)>,
    /// Each copy's commit and applied index at the last step.
    last: BTreeMap<Key, (u64, u64)>,
    /// The last entry row of each group and index in the life's view: an
    /// entry applied is committed, so it is the one applied.
    at: BTreeMap<(Key, u64), u64>,
}

impl Copies {
    /// Indexes the entry rows of the thread's groups in the life's view, a
    /// member change's among them: it may have taken a batch's place.
    fn index(&mut self, rows: &[&[u8]], map: &Map<'_>) {
        use wire::rows::Body;
        for (chain, raw) in (1u64..).zip(rows) {
            let Ok(row) = Reader::new(raw).log_row() else { continue };
            if !map.of(&row.group) {
                continue;
            }
            let index = match row.any_body() {
                Some(Body::Entry(e)) => e.index,
                Some(Body::Member { index, .. }) => index,
                _ => continue,
            };
            self.at.insert(((row.group.resource, row.group.group), index), chain);
        }
    }

    /// The records of input `n` past its frames: its own entries, then each
    /// copy's commit and applies.
    fn records(&mut self, view: &mut Vec<u8>, n: u64, out: &NodeOut, node: &Node, rows: &[&[u8]]) {
        let n = u32::try_from(n).expect("a life's inputs fit 32 bits").to_le_bytes();
        let head = |view: &mut Vec<u8>, kind: u8, key: &Key, index: u64| {
            view.push(kind);
            view.extend_from_slice(&n);
            view.extend_from_slice(&key.0);
            view.extend_from_slice(&key.1.to_le_bytes());
            view.extend_from_slice(&index.to_le_bytes());
        };
        let bytes = |view: &mut Vec<u8>, b: &[u8]| {
            view.extend_from_slice(&u32::try_from(b.len()).expect("a batch fits 32 bits").to_le_bytes());
            view.extend_from_slice(b);
        };
        let views: Vec<(Key, kernel::CopyView)> = node.copies().collect();
        for (key, v) in &views {
            if v.leads {
                self.led.insert((*key, v.term));
            }
        }
        for row in &out.rows {
            let RowBody::Entry { index, term, batch } = &row.body else { continue };
            let key = (row.group.resource, row.group.group);
            if batch.is_empty() || !self.led.contains(&(key, *term)) {
                continue;
            }
            view.push(SENT_BATCH);
            view.extend_from_slice(&n);
            view.extend_from_slice(&key.0);
            view.extend_from_slice(&key.1.to_le_bytes());
            bytes(view, batch);
            head(view, SENT_APPENDED, &key, *index);
        }
        for (key, v) in &views {
            let (commit, applied) = self.last.insert(*key, (v.commit, v.applied)).unwrap_or((0, 0));
            if v.commit > commit {
                head(view, SENT_COMMITTED, key, v.commit);
            }
            // A copy made again applies from its start.
            let from = if v.applied < applied { 1 } else { applied + 1 };
            for index in from..=v.applied {
                let batch = self.at.get(&(*key, index)).and_then(|&c| rows.get(ix64(c - 1))).and_then(|r| batch_of(r));
                if let Some(b) = batch.filter(|b| !b.is_empty()) {
                    head(view, SENT_APPLY, key, index);
                    bytes(view, b);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate std;

    use super::{
        replay_sent, replay_server, At, Copies, Map, Opts, Own, SENT_APPENDED, SENT_APPLY, SENT_BATCH, SENT_COMMITTED,
        SENT_FRAME,
    };
    use crate::exec::Exec;
    use crate::full::{FullConfig, FullWorld, Setting};
    use crate::full_client::{run_full_seed, Driver};
    use crate::num::ix64;
    use crate::replay_hub::replay_views;
    use crate::rng::mix;
    use alloc::borrow::ToOwned;
    use alloc::string::{String, ToString};
    use alloc::vec;
    use alloc::vec::Vec;
    use core::panic::AssertUnwindSafe;
    use kernel::flow::Dials;
    use std::panic::catch_unwind;
    use wire::file::{Header, HEADER};
    use wire::journal::{put_entry, put_segment, Entry, Segment};
    use wire::rows::{put_member, Conf};
    use wire::tape::{put_event, put_header, Event, Group};

    /// One server's trace: its tapes, life 1 first, each life's ids as
    /// text, and its journal.
    type Server = (Vec<Vec<u8>>, Vec<String>, Vec<u8>);

    fn world(cfg: FullConfig, readers: bool) -> (Exec<FullWorld>, Driver) {
        let mut e = Exec::new(FullWorld::new(cfg));
        let mut d = Driver::new(cfg);
        if readers {
            e.world_mut().set_ring_cap(1);
            d.set_readers(true);
        }
        (e, d)
    }

    fn trace(w: &FullWorld) -> Vec<Server> {
        (0..w.config().servers)
            .map(|s| {
                let tapes = w.trace(s).iter().flatten().map(|t| t.to_vec()).collect();
                (tapes, w.ids(s).into_iter().map(String::from).collect(), w.journal(s).bytes().to_vec())
            })
            .collect()
    }

    fn opts(cfg: FullConfig, seed: u64, server: u32, readers: bool) -> Opts {
        Opts {
            names: cfg.names(),
            seed,
            server,
            every: 1,
            dials: if readers { Dials { ring_cap: 1, ..cfg.dials() } } else { cfg.dials() },
            plant: None,
            setting: Setting::One,
            ping_ms: cfg.ping_ms,
        }
    }

    /// A replay's end, or its panic's words, and where it stopped.
    type Replayed = (Result<Result<u64, String>, String>, At);

    #[test]
    fn a_batch_a_member_change_took_the_place_of_is_not_the_one_applied() {
        let g = Group { resource: [1; 16], group: 1 };
        let (mut batch, mut member) = (Vec::new(), Vec::new());
        put_entry(&mut batch, 1, &g, &Entry { index: 40, term: 4, batch: Some(b"sealed by a leader that lost") });
        put_member(&mut member, 2, &g, 40, 5, Conf::Leave);
        let rows = [&batch[..], &member[..]];
        let mut copies = Copies::default();
        copies.index(&rows, &Map::new(Own::Chain, &rows));
        assert_eq!(copies.at.get(&((g.resource, g.group), 40)), Some(&2));
    }

    /// The lives from `first` replayed, each its tape and its ids.
    fn replay(o: &Opts, first: u32, tapes: &[Vec<u8>], ids: &[String], journal: &[u8]) -> Replayed {
        let mut at: At = [0; 4];
        let t: Vec<Vec<&[u8]>> = tapes.iter().map(|tape| vec![&tape[..]]).collect();
        let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
        let r = catch_unwind(AssertUnwindSafe(|| replay_server(o, first, (&t, &ids), journal, &mut at)));
        (r.map_err(|p| text(p.as_ref())), at)
    }

    fn text(p: &(dyn core::any::Any + Send)) -> String {
        p.downcast_ref::<String>()
            .cloned()
            .or_else(|| p.downcast_ref::<&str>().map(|s| (*s).to_owned()))
            .unwrap_or_default()
    }

    /// Each event's start, length and kind, after the header.
    fn spans(t: &[u8]) -> Vec<(usize, usize, u8)> {
        let mut out = Vec::new();
        let mut at = HEADER as usize;
        while at < t.len() {
            let mut r = wire::Reader::new(&t[at..]);
            let _ = r.tape_event().expect("an event");
            let len = t.len() - at - ix64(r.left());
            out.push((at, len, t[at]));
            at += len;
        }
        out
    }

    #[test]
    fn every_tape_of_twenty_seeds_replays_the_same() {
        for (cfg, readers, seeds) in
            [(FullConfig::BASE, false, 20), (FullConfig::SOLO, false, 20), (FullConfig::BASE, true, 10)]
        {
            let (mut e, mut d) = world(cfg, readers);
            for seed in 1..=seeds {
                run_full_seed(&mut e, &mut d, seed);
                let mut inputs = 0;
                for (s, (tapes, ids, journal)) in (0..).zip(trace(e.world())) {
                    let (r, _) = replay(&opts(cfg, seed, s, readers), 1, &tapes, &ids, &journal);
                    let n = r.expect("no fault").unwrap_or_else(|w| panic!("{} seed {seed} server {s}: {w}", cfg.name));
                    inputs += n;
                }
                assert_eq!(inputs, e.world().counters.node_steps, "{} seed {seed}: every step replayed", cfg.name);
            }
        }
    }

    /// Every tape of `base`, `solo` and `crash` replays the same
    /// (spec/SHELL.md 5.1), its durable marks, boot pieces and read-backs
    /// read from the life's view of the journal, a crash's lost rows and
    /// all.
    #[test]
    fn every_tape_replays_the_same() {
        let (mut boots, mut lost) = (0, 0);
        for cfg in [FullConfig::BASE, FullConfig::SOLO, FullConfig::CRASH] {
            let (mut e, mut d) = world(cfg, false);
            for seed in 1..=10 {
                run_full_seed(&mut e, &mut d, seed);
                let mut inputs = 0;
                for (s, (tapes, ids, journal)) in (0..).zip(trace(e.world())) {
                    let (r, _) = replay(&opts(cfg, seed, s, false), 1, &tapes, &ids, &journal);
                    let n = r.expect("no fault").unwrap_or_else(|w| panic!("{} seed {seed} server {s}: {w}", cfg.name));
                    inputs += n;
                    boots += tapes.iter().flat_map(|t| spans(t)).filter(|x| x.2 == 6).count();
                }
                assert_eq!(inputs, e.world().counters.node_steps, "{} seed {seed}: every step replayed", cfg.name);
                lost += e.world().counters.rows_lost;
            }
        }
        assert!(boots > 0 && lost > 0, "{boots} boot pieces, {lost} rows lost");
    }

    /// Every tape of `wipe` replays the same, the machine that takes a
    /// wiped one's name among them: its Node is made under the name its
    /// tape's header gives, with the configuration's names as members.
    /// The run stops before the heal, which `finish` ends red while Node does not heal (spec/HEAL.md 5.1).
    #[test]
    fn a_wiped_machine_s_tapes_replay_the_same() {
        let cfg = FullConfig::WIPE;
        let (mut e, mut d) = world(cfg, false);
        let mut third = 0;
        for seed in 1..=5 {
            e.begin(seed, cfg.chaos);
            d.reset(seed);
            d.run_to_end(&mut e);
            let mut inputs = 0;
            for (s, (tapes, ids, journal)) in (0..).zip(trace(e.world())) {
                let (r, _) = replay(&opts(cfg, seed, s, false), 1, &tapes, &ids, &journal);
                inputs += r.expect("no fault").unwrap_or_else(|w| panic!("wipe seed {seed} server {s}: {w}"));
                third += if s == 3 { tapes.len() } else { 0 };
            }
            assert_eq!(inputs, e.world().counters.node_steps, "wipe seed {seed}: every step replayed");
        }
        assert!(third > 0, "the machine that takes a wiped one's name ran no life");
    }

    /// The sent view: each batch a copy applied was one a leader wrote as
    /// its own entry, its `SENT_APPENDED` after it, and copies' commits
    /// rise; the life replays the same with it as without.
    #[test]
    fn the_sent_view_holds_the_copies_facts() {
        let cfg = FullConfig::BASE;
        let (mut e, mut d) = world(cfg, false);
        let (mut appended, mut commits, mut applies) = (0, 0, 0);
        for seed in 1..=3 {
            run_full_seed(&mut e, &mut d, seed);
            let (mut proposed, mut applied): (Vec<Vec<u8>>, Vec<Vec<u8>>) = (Vec::new(), Vec::new());
            for (s, (tapes, ids, journal)) in (0..).zip(trace(e.world())) {
                for ((life, t), i) in (1..).zip(&tapes).zip(&ids) {
                    let mut at: At = [0; 4];
                    let mut view = Vec::new();
                    let o = opts(cfg, seed, s, false);
                    let n = replay_sent(&o, (life, 0), (t, i), &journal, &mut at, &mut view)
                        .unwrap_or_else(|w| panic!("seed {seed} server {s} life {life}: {w}"));
                    let (whole, _) = replay(&o, life, core::slice::from_ref(t), core::slice::from_ref(i), &journal);
                    assert_eq!(whole, Ok(Ok(n)), "seed {seed} server {s} life {life}: the same inputs");
                    let word = |i: usize| ix64(u64::from(u32::from_le_bytes(view[i..i + 4].try_into().expect("4"))));
                    let mut i = 0;
                    let mut batch = false;
                    while i < view.len() {
                        match view[i] {
                            SENT_FRAME => i += 13 + word(i + 9),
                            SENT_BATCH => {
                                proposed.push(view[i + 27..i + 27 + word(i + 23)].to_vec());
                                batch = true;
                                i += 27 + word(i + 23);
                                continue;
                            }
                            SENT_APPENDED => {
                                assert!(batch, "an own entry's record follows its batch");
                                appended += 1;
                                i += 31;
                            }
                            SENT_COMMITTED => {
                                commits += 1;
                                i += 31;
                            }
                            SENT_APPLY => {
                                applied.push(view[i + 35..i + 35 + word(i + 31)].to_vec());
                                applies += 1;
                                i += 35 + word(i + 31);
                            }
                            k => panic!("a record of kind {k}"),
                        }
                        batch = false;
                    }
                }
            }
            for b in &applied {
                assert!(proposed.contains(b), "seed {seed}: a batch applied that no leader wrote as its own");
            }
        }
        assert!(appended > 100 && commits > 100 && applies > 100, "{appended} {commits} {applies}");
    }

    /// R9's line view (spec/RECORDER.md 2.8): one record a line call, in
    /// the tape's order, each with its input's number; each take's bytes
    /// read whole as items of the kinds Node gives; and the life replays
    /// the same with it as without.
    #[test]
    fn the_line_view_names_each_line_call() {
        let cfg = FullConfig::BASE;
        let (mut e, mut d) = world(cfg, false);
        let (mut calls, mut items) = (0, 0);
        // Twelve seeds: fewer make too few line calls for the bar below.
        for seed in 1..=12 {
            run_full_seed(&mut e, &mut d, seed);
            for (s, (tapes, ids, journal)) in (0..).zip(trace(e.world())) {
                for ((life, t), i) in (1..).zip(&tapes).zip(&ids) {
                    let mut at: At = [0; 4];
                    let mut view = Vec::new();
                    let o = opts(cfg, seed, s, false);
                    let n = replay_views(&o, life, (&[t], i), &journal, &mut at, None, &mut view)
                        .unwrap_or_else(|w| panic!("seed {seed} server {s} life {life}: {w}"));
                    let (whole, _) = replay(&o, life, core::slice::from_ref(t), core::slice::from_ref(i), &journal);
                    assert_eq!(whole, Ok(Ok(n)), "seed {seed} server {s} life {life}: the same inputs");
                    // The tape's line calls, each with its input's number.
                    let mut want = Vec::new();
                    let mut input = 0u32;
                    for (_, _, k) in spans(t) {
                        if k == 17 {
                            continue;
                        }
                        input += 1;
                        if [8, 11, 12, 13, 14, 15, 19].contains(&k) {
                            want.push((k, input));
                        }
                    }
                    let mut got = Vec::new();
                    let mut at = 0;
                    while at < view.len() {
                        let k = view[at];
                        let n = u32::from_le_bytes(view[at + 1..at + 5].try_into().expect("four bytes"));
                        let line = u64::from_le_bytes(view[at + 5..at + 13].try_into().expect("eight bytes"));
                        at += 13;
                        if k == 11 || k == 13 {
                            let body = &view[at..at + ix64(line)];
                            at += ix64(line);
                            let mut i = 0;
                            while i < body.len() {
                                assert!([1, 2, 3, 7, 9, 10, 11, 13].contains(&body[i]), "an item of kind {}", body[i]);
                                let len = u32::from_le_bytes(body[i + 1..i + 5].try_into().expect("four bytes"));
                                i += 5 + ix64(u64::from(len));
                                items += 1;
                            }
                            assert_eq!(i, body.len(), "a take's items end at its end");
                        }
                        got.push((k, n));
                    }
                    calls += got.len();
                    assert_eq!(got, want, "seed {seed} server {s} life {life}: one record a line call");
                }
            }
        }
        assert!(calls > 1000 && items > 1000, "{calls} line calls, {items} items");
    }

    /// The fault seed (spec/SHELL.md 5.1): on `base`, the first batch a
    /// restore on server 1 applies goes bad as the disk reads it; the first
    /// seed from 1 where a restore there applies one faults its apply at
    /// that boot piece, the tape's last event, and the replay faults there
    /// with the same text; every other server's tapes replay the same.
    #[test]
    fn the_fault_seed_replays_to_its_fault() {
        let cfg = FullConfig::BASE;
        let (mut e, mut d) = world(cfg, false);
        e.world_mut().set_rot(Some(1));
        let (seed, said) = (1..=20)
            .find_map(|seed| {
                let run = catch_unwind(AssertUnwindSafe(|| run_full_seed(&mut e, &mut d, seed)));
                let said = text(run.err()?.as_ref());
                Some((seed, said))
            })
            .expect("a seed of the first 20 faults");
        assert!(said.starts_with("batch-checksum.1: "), "seed {seed}: {said}");
        let mut faulted = 0;
        for (s, (tapes, ids, journal)) in (0..).zip(trace(e.world())) {
            let (r, at) = replay(&opts(cfg, seed, s, false), 1, &tapes, &ids, &journal);
            match r {
                Ok(r) => assert!(r.is_ok(), "server {s}: {r:?}"),
                Err(fault) => {
                    faulted += 1;
                    assert_eq!((s, fault.as_str()), (1, said.as_str()), "server 1 faults with the run's text");
                    let sp = spans(tapes.last().expect("a tape"));
                    let &(_, _, k) = sp.last().expect("an event");
                    let inputs = sp.iter().filter(|x| x.2 != 17).count() as u64;
                    assert_eq!(k, 6, "the tape's last event is a boot piece");
                    assert_eq!(at, [tapes.len() as u64, inputs, sp.len() as u64 - 1, 6], "at its last input");
                }
            }
        }
        assert_eq!(faulted, 1, "one server faults");
    }

    /// The input events of a tape, by their spans, with two neighbours
    /// swapped and the digests left where they are.
    fn swapped(t: &[u8], k: usize) -> Vec<u8> {
        let sp = spans(t);
        let inputs: Vec<(usize, usize, u8)> = sp.iter().copied().filter(|x| x.2 != 17).collect();
        let (a, b) = (inputs[k], inputs[k + 1]);
        let mut out = t[..HEADER as usize].to_vec();
        for &(at, len, kind) in &sp {
            let from = if kind == 17 {
                at
            } else if at == a.0 {
                b.0
            } else if at == b.0 {
                a.0
            } else {
                at
            };
            let len = if kind == 17 {
                len
            } else if at == a.0 {
                b.1
            } else if at == b.0 {
                a.1
            } else {
                len
            };
            out.extend_from_slice(&t[from..from + len]);
        }
        out
    }

    /// RP9's native twin (spec/RECORDER.md 2.7): on 100 tapes of `base`,
    /// two neighbouring inputs swapped; at least one replay differs.
    #[test]
    fn rp9_a_swap_of_two_neighbouring_inputs_differs() {
        let cfg = FullConfig::BASE;
        let (mut e, mut d) = world(cfg, false);
        let (mut tapes, mut differ) = (0u64, 0u64);
        let mut seed = 0;
        while tapes < 100 {
            seed += 1;
            run_full_seed(&mut e, &mut d, seed);
            for (s, (lives, ids, journal)) in (0..).zip(trace(e.world())) {
                for ((l, t), i) in (1u32..).zip(&lives).zip(&ids) {
                    let n = u64::try_from(spans(t).iter().filter(|x| x.2 != 17).count()).expect("fits");
                    if tapes == 100 || n < 2 {
                        continue;
                    }
                    tapes += 1;
                    let k = ix64(mix(tapes) % (n - 1));
                    let (r, _) =
                        replay(&opts(cfg, seed, s, false), l, &[swapped(t, k)], core::slice::from_ref(i), &journal);
                    if !matches!(r, Ok(Ok(_))) {
                        differ += 1;
                    }
                }
            }
        }
        assert!(differ >= 1, "no swap of 100 differs");
    }

    /// One life's hand-made tape: the header, then the events.
    fn tape_of(events: &[Event<'_>]) -> Vec<u8> {
        let mut t = Vec::new();
        put_header(&mut t, &Header { epoch: 1, member: crate::full::member_id(0) });
        for e in events {
            put_event(&mut t, e);
        }
        t
    }

    #[test]
    fn each_difference_is_named() {
        let cfg = FullConfig::SOLO;
        let (mut e, mut d) = world(cfg, false);
        run_full_seed(&mut e, &mut d, 1);
        let (tapes, ids, journal) = trace(e.world()).remove(0);
        let ids = &ids[..1];
        let o = opts(cfg, 1, 0, false);
        let t = &tapes[0];
        let sp = spans(t);
        // A digest's byte changed: its effects.
        let (at, len, _) = sp[1];
        let mut bad = t.clone();
        bad[at + len - 1] ^= 1;
        let (r, _) = replay(&o, 1, &[bad], ids, &journal);
        let want = alloc::format!("life 1: differs at input 1 (event 0, kind {}): its effects", sp[0].2);
        assert_eq!(r, Ok(Err(want)));
        // The tape cut after an input's event: the replay went on.
        let (at, len, k) = sp[4];
        let (r, _) = replay(&o, 1, &[t[..at + len].to_vec()], ids, &journal);
        assert_eq!(
            r,
            Ok(Err(alloc::format!(
                "life 1: differs at input 3 (event 4, kind {k}): no digest after it on the tape, and the replay went on"
            )))
        );
        // A pointer past the journal.
        let mut empty = Vec::new();
        put_segment(
            &mut empty,
            &Segment { header: Header { epoch: 1, member: crate::full::member_id(0) }, first: 1, reserve: false },
        );
        let past = tape_of(&[Event::Past { link: 0, sub: 1, index: 5, entry: (1, 1).into() }]);
        let (r, _) = replay(&o, 1, &[past], ids, &empty);
        let r = r.expect("no fault").expect_err("a pointer past the journal");
        assert!(r.starts_with("life 1: input "), "{r}");
        assert!(r.ends_with("which the journal does not hold"), "{r}");
        // An event that does not come back as it was: its record. A log
        // read's batch whose row is empty goes on again as no batch.
        let mut j = Vec::new();
        put_segment(
            &mut j,
            &Segment { header: Header { epoch: 1, member: crate::full::member_id(0) }, first: 1, reserve: false },
        );
        put_entry(&mut j, 1, &Group { resource: [1; 16], group: 0 }, &Entry { index: 5, term: 1, batch: None });
        let past = tape_of(&[Event::Past { link: 0, sub: 1, index: 5, entry: (1, 1).into() }]);
        let (r, _) = replay(&o, 1, &[past], ids, &j);
        assert_eq!(r, Ok(Err("life 1: differs at input 1 (event 0, kind 21): its record".to_string())));
        // A tape that does not read: its header's checksum.
        let mut odd = tape_of(&[]);
        odd[HEADER as usize - 1] ^= 1;
        let (r, _) = replay(&o, 1, &[odd], ids, &journal);
        assert_eq!(r, Ok(Err("life 1: the tape does not read at byte 0: HeaderCrc".to_string())));
    }
}
