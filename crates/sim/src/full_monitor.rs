//! The monitors of the full-stack world (server/DESIGN.md 5.2; 2.1). Each
//! fails the seed with `monitor: <name>: ...` at the step that broke it.
//!
//! - `frames`: every frame a Node sends reads whole under the cap, in
//!   version 1, each message by its verb's strict reader, each `moved` with
//!   its `where`; each batch a Node proposes reads strictly; a frame a
//!   server must refuse closes its link in that step, and one it must take
//!   keeps it, with its asks in their legal form; an `ASK` that came on a
//!   member link never goes out on one (one member hop), unless the step
//!   read the same key from a client link or a hand-in (two lives of one
//!   deriver's name, on two servers, write the same streams and may make
//!   the same key: the configuration `two`), and a copy goes out on a
//!   member link at most once in a life (forwarded once); a Node never
//!   holds two member links up to one peer id (spec/HEAL.md 2.1).
//! - `world`: a `LinkUp` whose `HELLO` names another project closes its
//!   link in that step; the world's own inputs tell Node the truth: each
//!   `Sent` gives the bytes Node handed out on its link since the last, as
//!   counted here from `out.frames`, every link with bytes handed out gets
//!   one before the next `Tick`, and no `Past` goes before another input
//!   waiting once `past_cap` bytes of `Past` have gone in a row; and each
//!   wake Node sets gets its server a turn by the end of the next tick, a
//!   turn counted only when it runs: by the server's first take after
//!   phase 8 gave it, before the server's next tick.
//! - `leader` (spec/SHELL.md 5.1): after each server tick with its queue
//!   empty, the leader known that Node's own Raft drive last told Node of
//!   each copy is what its Raft knows ([`Monitor::told`]).
//! - `node-asks`: each write or hint Node reads on a client link gets one
//!   `ANSWER` on that link, unless the link goes first; a forwarded one gets
//!   it by the first `Tick` at or past its deadline; no `ANSWER` on a client
//!   link answers an ask that is not open. Each own ask (server/DESIGN.md
//!   2.10), a write or a hint Node reads by call 1, is open until its
//!   life's main thread takes one kind 9 item for it, and no kind 9 item
//!   answers an own ask that is not open. An own ask's answer waits for a
//!   take, so a forwarded one is held to it by the seed's end, through
//!   [`Monitor::open_asks`], not at its deadline's tick. A client's root
//!   call (server/DESIGN.md 2.9), and an own call, is open as a write is,
//!   until its end's answer leaves on its link or comes up as its kind 9.
//! - `raft`: [`RaftMonitor`], on each index a copy applied and
//!   each copy that leads, read after each step from Node's view of its
//!   copies and the server's log as written ([`Monitor::copies`]).
//! - `journal`: each journal pointer a log read or a member frame's
//!   pointer form (R12) hands Node names the rows of its batches, read on
//!   the input Node takes. The
//!   world's (`full.rs`), since it holds the journals.
//! - `after-lapse`, Node's half (`full_lapse.rs`): no batch a server
//!   proposes holds a record of a session judged after its life applied the
//!   session's lapse, but the session's end, and every end names a session
//!   whose lapse the life applied. It is read after each step
//!   ([`Monitor::copies`]), in the order Node did them
//!   (`kernel::Node::take_done`): each apply, each gain, and each batch
//!   Node sealed.
//! - `one-leader` (spec/SHELL.md 5.1): no two servers' copies of one group
//!   lead in one term, read from each copy's role after every step; and no
//!   two rows of one group, index and term, on any server, hold different
//!   batches ([`Monitor::one_leader`]).
//! - `durable` is the world's (`full.rs`), since it reads every server's
//!   disk: each entry a copy applied is, from then on, in the flushed log
//!   of a majority of the servers.
//! - `flow`: `Node::faults()` stays empty. Its watch of local readers is
//!   the world's (`full.rs`), since it reads the disks.
//! - `new-peer` and `voters` are the world's (`full_machines.rs`), since
//!   they read which machine is at each link's other end, which started
//!   and which were killed for good; `frames` hands `new-peer` each Raft
//!   message's head as it reads the verb ([`Monitor::raft_heads`]).
//! - `disk-full` (spec/HEAL.md 5.1): (1) here, an `ANSWER` `disk-full` on a
//!   client link answers a write with a change that is not a remove; `frames`
//!   counts the refusals for (2) and (3), which read the disks (`full_disk.rs`).
//!
//! `finish` is the world's own, at the end of a seed (`full.rs`).

use crate::full_disk::data;
use crate::full_lapse::Lapses;
use crate::full_raft::RaftMonitor;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use kernel::{LineCall, LogRead, Node, NodeIn, NodeOut, BAD_SHAPE, WRONG_PROJECT};
use wire::answer::{answer, DONE};
use wire::ask::AskKind;
use wire::code::{DISK_FULL, MOVED};
use wire::frame::{self, ANSWER, ASK, DELTA, END, HELLO, PING, SNAP, SUB};
use wire::line::HAND_IN_VERB;
use wire::link::{hello, ping};
use wire::{Keys, Refused};

/// Bit 31 of an open ask's link: a local link, an own ask's, as Node names
/// it (server/DESIGN.md 2.10). The world numbers its links below it.
pub const LOCAL: u32 = 1 << 31;

/// An ask a Node read on a client link, still open.
#[derive(Clone, Copy, Debug)]
struct Open {
    /// Field 9, in milliseconds.
    time_left: u64,
    /// Forwarded on a member link: the deadline counts from this Node
    /// time, or from the life's first tick when none yet.
    forwarded: Option<Option<u64>>,
    /// The kernel thread whose Node read it, and its key: an attempt held
    /// for a lapse may be forwarded steps after it was read (spec/SHELL.md
    /// 2.15).
    thread: u32,
    key: HopKey,
    /// A write with a change that is not a remove (`disk-full` (1)).
    data: bool,
}

/// What the monitors keep of one kernel thread of a life (spec/SHELL.md 2.15).
#[derive(Debug, Default)]
struct Of {
    /// The last tick's time its Node was given, in milliseconds.
    now: Option<u64>,
    /// Member links up, each its peer id, from its `HELLO`.
    members: BTreeMap<u32, u64>,
    /// Bytes of `out.frames` handed out on each link the world knows, since
    /// the last `Sent` the world owes for it.
    handed: BTreeMap<u32, u64>,
    /// Of those, the bytes a client link's credit or socket holds back.
    held: BTreeMap<u32, u64>,
    /// Bytes each link's next `Sent` must give, from the world's last count
    /// ([`Monitor::sents`]); a link closed since may get its `Sent` or not.
    due: BTreeMap<u32, (u64, bool)>,
    /// Bytes of `Past` given in a row.
    past_run: u64,
}

impl Of {
    /// A link went: what was handed out on it needs no `Sent`.
    fn link_gone(&mut self, link: u32) {
        self.members.remove(&link);
        self.handed.remove(&link);
        self.held.remove(&link);
        if let Some(d) = self.due.get_mut(&link) {
            d.1 = true;
        }
    }
}

/// One server life's view.
#[derive(Debug, Default)]
struct Life {
    /// Its kernel threads', by number.
    threads: BTreeMap<u32, Of>,
    /// Open asks, by link and ask number.
    open: BTreeMap<(u32, u64), Open>,
    /// The keys of asks that came on a member link.
    hops: BTreeSet<HopKey>,
    /// The keys of the copies sent on a member link: a client's copy is
    /// forwarded once (server/DESIGN.md 2.5, step 6).
    forwarded: BTreeSet<HopKey>,
    /// The tick of the first wake Node set since the server's last turn.
    woken: Option<u32>,
    /// The tick phase 8 gave the server a turn, until the turn's first take pays it.
    turn: Option<u32>,
    /// A take outside a turn came since Node's wake: a driver of its own,
    /// as the WASM build's client check, may take so, and take what the
    /// wake was for.
    took_early: bool,
    /// The last tick a wake of Node's was owed a turn in this life: the
    /// tick it was set, or a server tick that found it still owed.
    last_owed: Option<u32>,
    /// The writes a run handed in by call 1, each its call's link and ask
    /// number and its number in the run, until the main thread takes its
    /// kind 9 item.
    hands: BTreeSet<(u32, u64, u64)>,
    /// The lapses this life applied, for `after-lapse`'s Node half
    /// (`full_lapse.rs`).
    lapses: Lapses,
    /// The last index each copy was seen to apply (`raft`).
    applied: BTreeMap<([u8; 16], u16), u64>,
}

/// What the monitors read of a step's input, copied out of it before the step takes it.
#[derive(Clone, Copy, Debug)]
pub enum Seen<'a> {
    LinkUp {
        link: u32,
        hello: &'a [u8],
    },
    LinkDown {
        link: u32,
    },
    /// A frame; with the places of the messages the thread takes, as kind
    /// 25 lists them, when it takes a part.
    Frame {
        link: u32,
        bytes: &'a [u8],
        list: Option<&'a [u8]>,
    },
    /// A tick, in milliseconds of the steady clock.
    Tick {
        ms: u64,
    },
    Sent {
        link: u32,
        count: u64,
    },
    /// A log read: a `Past`'s bytes, or none for a `LogFrom`.
    Log {
        past: Option<u64>,
    },
    /// A hand-in, call 1: own asks, each a local link and a whole `ASK`.
    HandIn {
        bytes: &'a [u8],
    },
    Other,
}

impl<'a> Seen<'a> {
    /// What the monitors read of input `i`.
    #[must_use]
    pub fn of(i: &NodeIn<'a>) -> Seen<'a> {
        match i {
            NodeIn::LinkUp { link, hello } => Seen::LinkUp { link: *link, hello },
            NodeIn::LinkDown { link } => Seen::LinkDown { link: *link },
            NodeIn::Frame { link, bytes } => Seen::Frame { link: *link, bytes, list: None },
            NodeIn::Part { link, list, bytes } => Seen::Frame { link: *link, bytes, list: Some(list) },
            NodeIn::Tick { steady_ns, .. } => Seen::Tick { ms: steady_ns / 1_000_000 },
            NodeIn::Sent { link, count } => Seen::Sent { link: *link, count: *count },
            NodeIn::Log { read: LogRead::Past { batch, .. }, .. } => Seen::Log { past: Some(crate::num::len64(batch)) },
            NodeIn::Log { .. } => Seen::Log { past: None },
            NodeIn::Line(LineCall::HandIn(bytes)) => Seen::HandIn { bytes },
            _ => Seen::Other,
        }
    }
}

/// A server's log as written, as the monitors read it: a group's entry at
/// an index, its term and its batch (empty for Raft's own).
pub type LogEntry<'a> = dyn Fn(([u8; 16], u16), u64) -> Option<(u64, &'a [u8])> + 'a;

/// A row as `one-leader` keys it: its group, index and term.
type RowKey = (([u8; 16], u16), u64, u64);

/// The last index a group's copy on a server really applied
/// (`after-lapse`): a `#sessions` thread under `group` keeps an entry that
/// lapses sessions unapplied until every other thread holds them.
pub type Applied<'a> = dyn Fn(([u8; 16], u16)) -> u64 + 'a;

/// What the world tells the monitors about a step's links.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Client,
    Member,
}

/// The monitors of one seed.
#[derive(Debug, Default)]
pub struct Monitor {
    lives: BTreeMap<u32, Life>,
    raft: BTreeMap<([u8; 16], u16), RaftMonitor>,
    /// For `one-leader`: the server whose copy led each group in each term,
    /// and the digest of each row of a group, index and term any server
    /// wrote.
    led: BTreeMap<(([u8; 16], u16), u64), u32>,
    rows: BTreeMap<RowKey, u64>,
    keys: Keys,
    /// `Dials::past_cap` of the world's Nodes.
    past_cap: u64,
    /// The id `#sessions` opened with, founded as any name's (spec/HEAL.md
    /// 2.3); all zeros, which no resource holds, before its first open.
    sessions: [u8; 16],
    /// Whether the servers have several kernel threads, so an attempt held
    /// for a lapse may go out steps after it was read.
    split: bool,
    /// Counts for the seed line and the tests.
    pub counts: Counts,
    /// How many answers a client link or a kind 9 item carried with each
    /// refusal code (spec/SHELL.md 2.15).
    pub refused: BTreeMap<u8, u64>,
    /// The head of each Raft message the step sent, for `new-peer`: its
    /// link, field 2 (the sender's peer id), field 3 (the receiver's), and
    /// whether it is a read index's ask.
    pub(crate) raft_heads: Vec<(u32, u64, u64, bool)>,
    /// The refusals `disk-full` the step's server judged, for `disk-full`
    /// (2): on a client link for an ask it did not forward, or a member's.
    pub(crate) disk_full: u32,
}

/// What the monitors saw, for the tests' coverage.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub asks: u64,
    pub answers: u64,
    /// Own asks read by call 1, and kind 9 items taken for them.
    pub own_asks: u64,
    pub own_answers: u64,
    /// Writes a run handed in by call 1, and kind 9 items taken for them.
    pub hand_writes: u64,
    pub hand_answers: u64,
    pub forwards: u64,
    pub refused_frames: u64,
    pub legal_again: u64,
    pub other_project: u64,
    pub applies: u64,
    /// Journal pointers the `journal` monitor checked.
    pub pointers: u64,
    /// `Sent`s checked against the bytes handed out.
    pub sents: u64,
    /// Copies whose leader known was checked against their Raft after a tick.
    pub leaders: u64,
    /// Turns phase 8 gave, each paid by its first take.
    pub turns: u64,
}

/// What a server must do with a frame on a link: close it, or keep it with
/// these asks, each its flags and its legal body; none when the frame holds
/// a verb slice 1 does not name, whose fate the monitor leaves alone. A
/// thread that takes a part takes the asks at the places `list` names.
fn expect(bytes: &[u8], role: Role, list: Option<&[u8]>, keys: &mut Keys) -> Option<Expected> {
    let Ok(f) = frame::read(bytes, frame::CAP) else { return Some((true, Vec::new(), false)) };
    if f.head.version != frame::VERSION {
        return Some((true, Vec::new(), false));
    }
    let mut asks = Vec::new();
    let mut again = false;
    let taken: Option<BTreeSet<u64>> = list.map(|l| wire::tape::rising(l).collect());
    for (place, m) in (0u64..).zip(f.messages()) {
        let mine = taken.as_ref().is_none_or(|t| t.contains(&place));
        let ok = match m.verb {
            HELLO | SNAP | DELTA => false,
            ANSWER => role == Role::Member && answer(m.flags, m.body, keys).is_ok(),
            // A group record, taken from a member alone (SHAPES 7.5), kept as it came.
            ASK if role == Role::Member && wire::system::system_ask(m.flags, m.body).is_ok() => {
                asks.extend(mine.then(|| (m.flags, m.body.to_vec())));
                true
            }
            ASK => match wire::ask::ask(m.flags, m.body, keys) {
                Ok(_) => {
                    asks.extend(mine.then(|| (m.flags, m.body.to_vec())));
                    true
                }
                Err(Refused::LongVarint | Refused::IntAsFloat | Refused::OtherNan) => {
                    let mut legal = Vec::new();
                    let ok = wire::again::ask(m.flags, m.body, &mut legal).is_ok()
                        && wire::ask::ask(m.flags, &legal, keys).is_ok();
                    if ok && mine {
                        asks.push((m.flags, legal));
                        again = true;
                    }
                    ok
                }
                Err(_) => false,
            },
            SUB => wire::flow::sub(m.body).is_ok(),
            END => wire::flow::end(m.body).is_ok(),
            PING => ping(m.flags, m.body).is_ok(),
            _ => return None,
        };
        if !ok {
            return Some((true, Vec::new(), false));
        }
    }
    Some((false, asks, again))
}

/// A write's key, as one member hop reads it: stream, number, copy, call
/// id. A writer's call ids count its attempts under its stream, so no two
/// copies of a stream share one.
type HopKey = (u64, u64, u64, u64);

/// What a frame asks of a server: close the link; or keep it with these
/// asks, each its flags and legal body, and whether one came in a form
/// read again.
type Expected = (bool, Vec<(u8, Vec<u8>)>, bool);

fn key_of(a: &wire::ask::Ask<'_>) -> HopKey {
    (a.stream, a.number, a.copy, a.call_id)
}

impl Monitor {
    /// A new seed, whose Nodes have `past_cap` as their dial; `split` when
    /// its servers have several kernel threads.
    pub fn reset(&mut self, past_cap: u64, split: bool) {
        self.split = split;
        self.lives.clear();
        self.raft.clear();
        self.led.clear();
        self.rows.clear();
        self.past_cap = past_cap;
        self.sessions = [0; 16];
        self.counts = Counts::default();
        self.refused.clear();
        self.raft_heads.clear();
        self.disk_full = 0;
    }

    /// The world counts the bytes a server's kernel thread handed out on
    /// each link, for the `Sent`s it gives before the thread's next `Tick`:
    /// each must give what was handed out on its link until now.
    pub fn sents(&mut self, server: u32, thread: u32) {
        let of = self.lives.entry(server).or_default().threads.entry(thread).or_default();
        for (link, n) in core::mem::take(&mut of.handed) {
            if n > 0 {
                of.due.entry(link).or_insert((0, false)).0 += n;
            }
        }
    }

    /// Bytes handed out on client link `link` that its credit or socket holds back (`full_credit.rs`):
    /// owed no `Sent` while `held`, then by the thread's next. Only bytes handed and not yet owed move.
    pub fn hold(&mut self, server: u32, thread: u32, link: u32, n: u64, held: bool) {
        let of = self.lives.entry(server).or_default().threads.entry(thread).or_default();
        let (from, to) = if held { (&mut of.handed, &mut of.held) } else { (&mut of.held, &mut of.handed) };
        let m = from.get(&link).map_or(0, |f| n.min(*f));
        *from.entry(link).or_insert(0) -= m;
        *to.entry(link).or_insert(0) += m;
    }

    /// An answer that carried a refusal, `code`; one that says `done` is
    /// none.
    fn refusal(&mut self, code: u8) {
        if code != DONE {
            *self.refused.entry(code).or_insert(0) += 1;
        }
    }

    /// A resource closed: its copies go.
    pub fn copies_end(&mut self, server: u32, resource: [u8; 16]) {
        if let Some(life) = self.lives.get_mut(&server) {
            life.applied.retain(|(r, _), _| *r != resource);
        }
    }

    /// After a server's tick with its queue empty (`leader`): the leader
    /// known that Node's Raft drive last told Node of a copy, `told`, is
    /// what its Raft knows, `raft` (spec/SHELL.md 5.1).
    ///
    /// # Panics
    /// `monitor: leader: ...` when it is not.
    pub fn told(
        &mut self,
        server: u32,
        (_, group): ([u8; 16], u16),
        told: (u64, Option<u32>),
        raft: (u64, Option<u32>),
    ) {
        assert!(
            told == raft,
            "monitor: leader: server {server} group {group}: Node was last told {told:?}, Raft says {raft:?}"
        );
        self.counts.leaders += 1;
    }

    /// After a step of `server` and the world's write of its rows
    /// (spec/SHELL.md 5.1): each copy's view after the step, `copies`, and
    /// the step's rows. `raft`: each index a copy applied since the last
    /// step, read from `entry` (the server's log as written: an index's
    /// term and batch), and each copy that leads, in its term.
    /// `after-lapse`: what the step did in Node's order, `done` (each
    /// apply, gain and seal; [`Lapses::done`]), an entry applied once
    /// `real` says its copy did.
    ///
    /// # Panics
    /// `monitor: raft: ...`, `monitor: after-lapse: ...` as the two
    /// monitors fail, and `monitor: raft: ...` for an index applied that
    /// the server's log does not hold.
    pub fn copies<'a>(
        &mut self,
        server: u32,
        copies: &[(([u8; 16], u16), kernel::CopyView)],
        entry: &LogEntry<'a>,
        rows: &[kernel::Row],
        done: &[kernel::Done],
        real: &Applied<'_>,
    ) -> Vec<(([u8; 16], u16), u64, u64)> {
        self.one_leader(server, copies, rows);
        let mut applied = Vec::new();
        let life = self.lives.entry(server).or_default();
        for &(key, v) in copies {
            let g = u32::from(key.1);
            let last = life.applied.insert(key, v.applied).unwrap_or(0);
            // A copy made again (a resource closed and opened) applies
            // from its start.
            let from = if v.applied < last { 1 } else { last + 1 };
            for index in from..=v.applied {
                let (term, data) = entry(key, index).unwrap_or_else(|| {
                    panic!(
                        "monitor: raft: group {g}, server {server} applied index {index}, which its log does not hold"
                    )
                });
                let mut d = crate::trace::Trace::new();
                d.varint(term);
                d.bytes(data);
                self.raft.entry(key).or_default().applies(g, server, index, d.value());
                self.counts.applies += 1;
                applied.push((key, index, term));
            }
            if v.leads {
                self.raft.entry(key).or_default().leads(g, v.term, u64::from(server) + 1);
            }
        }
        life.lapses.done(server, self.sessions, done, entry, real, &mut self.keys);
        applied
    }

    /// How many terms of a group a copy was seen leading in, after a step:
    /// the seed line's gains.
    #[must_use]
    pub fn leads_seen(&self) -> u64 {
        self.led.keys().map(|_| 1u64).sum()
    }

    /// `one-leader` (spec/SHELL.md 5.1), after a step of `server`: no two
    /// servers' copies of one group lead in one term, read from each copy's
    /// role; and no two rows of one group, index and term, on any server,
    /// hold different batches.
    ///
    /// # Panics
    /// `monitor: one-leader: ...` when either breaks.
    pub fn one_leader(&mut self, server: u32, copies: &[(([u8; 16], u16), kernel::CopyView)], rows: &[kernel::Row]) {
        for (key, v) in copies.iter().filter(|c| c.1.leads) {
            let first = *self.led.entry((*key, v.term)).or_insert(server);
            assert!(
                first == server,
                "monitor: one-leader: group {} has two leaders in term {}: servers {first} and {server}",
                key.1,
                v.term
            );
        }
        for row in rows {
            let kernel::RowBody::Entry { index, term, batch } = &row.body else { continue };
            let key = ((row.group.resource, row.group.group), *index, *term);
            let d = crate::trace::digest(batch);
            let first = *self.rows.entry(key).or_insert(d);
            assert!(
                first == d,
                "monitor: one-leader: server {server} wrote index {index} of group {} in term {term} with a batch another row of it does not hold",
                row.group.group
            );
        }
    }

    /// Node set `out.wake` in a step at tick `now` (`world`): its server
    /// owes a turn.
    pub fn woke(&mut self, server: u32, now: u32) {
        let life = self.lives.entry(server).or_default();
        if life.woken.is_none() {
            life.took_early = false;
        }
        let _ = life.woken.get_or_insert(now);
        life.last_owed = Some(now);
    }

    /// The last tick a wake of Node's was owed a turn in the server's life,
    /// if any, at tick `now`: a wake still owed counts as owed at `now`.
    #[must_use]
    pub fn last_owed(&self, server: u32, now: u32) -> Option<u32> {
        let life = self.lives.get(&server)?;
        if life.woken.is_some() || life.turn.is_some() {
            return Some(now);
        }
        life.last_owed
    }

    /// Phase 8 of tick `now` asked whether `server` was woken, and the
    /// world said `woken` (`world`): a wake Node set before the ask must
    /// say yes. A yes leaves the turn owed until its first take
    /// ([`Monitor::took`]): phase 8's word alone pays nothing.
    ///
    /// # Panics
    /// `monitor: world: ...` when the world says no to a wake owed.
    pub fn asked(&mut self, server: u32, woken: bool, now: u32) {
        let life = self.lives.entry(server).or_default();
        if let Some(at) = life.woken {
            assert!(
                woken,
                "monitor: world: server {server}: Node woke its main thread at tick {at}, and phase 8 gave no turn"
            );
        }
        if woken {
            life.woken = None;
            life.turn = Some(now);
        }
    }

    /// `#sessions` opened with `id`.
    pub fn sessions_opened(&mut self, id: [u8; 16]) {
        self.sessions = id;
    }

    /// The server's main thread takes (call 2) (`world`): the first take
    /// after phase 8 gave a turn is that turn, running, and pays it. That
    /// take gives an item, or lets go rows made and removed since the wake
    /// (SURFACE 5.15), unless a take outside a turn came since the wake;
    /// `nothing` says it did neither.
    ///
    /// # Panics
    /// `monitor: turn: ...` when a turn's first take did neither.
    pub fn took(&mut self, server: u32, nothing: bool) {
        if let Some(life) = self.lives.get_mut(&server) {
            if life.turn.take().is_some() {
                self.counts.turns += 1;
                assert!(
                    !nothing || life.took_early,
                    "monitor: turn: server {server} woke to nothing: its turn's first take gave nothing"
                );
                life.took_early = false;
            } else if life.woken.is_some() {
                life.took_early = true;
            }
        }
    }

    /// A server's tick at `now` (`world`): a wake owed since before the
    /// last tick has had its phase 8, and a turn phase 8 gave in a tick
    /// before has run.
    ///
    /// # Panics
    /// `monitor: world: ...` when either is still owed.
    pub fn turn_due(&mut self, server: u32, now: u32) {
        let Some(life) = self.lives.get_mut(&server) else { return };
        if life.woken.is_some() || life.turn.is_some() {
            life.last_owed = Some(now);
        }
        if let Some(at) = life.woken {
            assert!(
                at + 2 > now,
                "monitor: world: server {server}: Node woke its main thread at tick {at}, and no turn came by tick {now}"
            );
        }
        if let Some(at) = life.turn {
            assert!(
                at >= now,
                "monitor: world: server {server}: phase 8 gave a turn at tick {at}, and no take came by tick {now}"
            );
        }
    }

    /// The end of a seed (`world`): no wake is still owed its turn, and no
    /// turn phase 8 gave is still to run. The heal is settled only when no
    /// turn is owed (server/DESIGN.md 2.1, "No turn owed at the end").
    ///
    /// # Panics
    /// `monitor: world: ...` when one is.
    pub fn turns_ran(&self) {
        for (server, life) in &self.lives {
            if let Some(at) = life.woken {
                panic!("monitor: world: server {server}: Node woke its main thread at tick {at}, and no turn came by the end");
            }
            if let Some(at) = life.turn {
                panic!(
                    "monitor: world: server {server}: phase 8 gave a turn at tick {at}, and no take came by the end"
                );
            }
        }
    }

    /// A server's life ended: what it held open goes with it.
    pub fn life_ends(&mut self, server: u32) {
        self.lives.remove(&server);
    }

    /// One kind 9 item a server's main thread took: the answer to own ask
    /// `ask` on local link `link`, its number 0, or, to the write numbered
    /// `number` that a run of the call `ask` on `link` handed in
    /// (`node-asks`). `code` is its outcome's.
    pub fn took_answer(&mut self, server: u32, (link, ask, number): (u32, u64, u64), code: u8) {
        self.refusal(code);
        let life = self.lives.entry(server).or_default();
        if number > 0 {
            assert!(
                life.hands.remove(&(link, ask, number)),
                "monitor: node-asks: server {server} answered write {number} of the run of call {ask} on link {link}, which no hand-in holds open"
            );
            self.counts.hand_answers += 1;
            return;
        }
        assert!(
            life.open.remove(&(LOCAL | link, ask)).is_some(),
            "monitor: node-asks: server {server} answered own ask {ask} on local link {link}, which is not open"
        );
        self.counts.own_answers += 1;
    }

    /// The asks still open on a server, each its link and ask number, an
    /// own ask's link with bit 31 set.
    #[must_use]
    pub fn open_asks(&self, server: u32) -> Vec<(u32, u64)> {
        let Some(l) = self.lives.get(&server) else { return Vec::new() };
        // A handed-in write not yet answered keeps its call's ask open.
        l.open.keys().copied().chain(l.hands.iter().map(|h| (h.0, h.1))).collect()
    }

    /// Checks one step of the Node of kernel thread `thread`. `role` gives a link's role, none for a link the
    /// world does not know (a local link, or one already gone).
    /// `waiting` says whether other inputs waited in the thread's queue
    /// when this one went.
    pub fn step(
        &mut self,
        (server, thread): (u32, u32),
        input: &Seen<'_>,
        waiting: bool,
        out: &NodeOut,
        node: &Node,
        role: &dyn Fn(u32) -> Option<Role>,
    ) {
        let life = self.lives.entry(server).or_default();
        let of = life.threads.entry(thread).or_default();
        let mut codes: Vec<u8> = Vec::new();
        match input {
            Seen::Log { past: Some(n) } => {
                assert!(
                    !waiting || of.past_run < self.past_cap,
                    "monitor: world: server {server}: a log read went before inputs waiting after {} bytes of `Past` in a row, past {}",
                    of.past_run,
                    self.past_cap
                );
                of.past_run += n;
            }
            Seen::Log { past: None } => {}
            _ => of.past_run = 0,
        }
        let closed: BTreeSet<u32> = out.closed.iter().map(|c| c.0).collect();
        let mut read_now: BTreeSet<(u32, u64)> = BTreeSet::new();
        // The keys of writes this step read from a client link or a hand-in:
        // such a key may go out on a member link though it came on one before.
        let mut fresh: BTreeSet<HopKey> = BTreeSet::new();
        match input {
            Seen::LinkUp { link, hello: h } => match hello(h) {
                // A directory's `HELLO` names no project, and `links.2`
                // does not reach its links (spec/HEAL.md 2.13).
                Ok(hl) if hl.project != "shop" && *link & kernel::DIRECTORY == 0 => {
                    self.counts.other_project += 1;
                    assert!(
                        out.closed.contains(&(*link, WRONG_PROJECT)),
                        "monitor: world: server {server} took link {link}, whose HELLO names project {:?}",
                        hl.project
                    );
                }
                Ok(hl) if role(*link) == Some(Role::Member) && !closed.contains(link) => {
                    of.members.insert(*link, kernel::members::peer_id(&hl.member, &hl.disk));
                }
                _ => {}
            },
            Seen::LinkDown { link } => {
                life.open.retain(|(l, _), o| l != link || o.thread != thread);
                of.link_gone(*link);
            }
            Seen::Sent { link, count } => {
                let want = of.due.remove(link).map_or(0, |d| d.0);
                assert!(
                    *count == want,
                    "monitor: world: server {server} link {link}: `Sent` gives {count} bytes, {want} were handed out since the last"
                );
                self.counts.sents += 1;
            }
            Seen::Frame { link, bytes, list } => {
                if let Some(r) = role(*link) {
                    if let Some((close, want, again)) = expect(bytes, r, *list, &mut self.keys) {
                        assert!(
                            !close || list.is_none(),
                            "monitor: frames: server {server} link {link}: a part of a frame it must refuse was handed on"
                        );
                        if close {
                            self.counts.refused_frames += 1;
                            assert!(
                                out.closed.contains(&(*link, BAD_SHAPE)),
                                "monitor: frames: server {server} kept link {link} after a frame it must refuse"
                            );
                        } else {
                            assert!(
                                !out.closed.contains(&(*link, BAD_SHAPE)),
                                "monitor: frames: server {server} closed link {link} on a frame it must take"
                            );
                        }
                        let got: Vec<(u8, Vec<u8>)> =
                            node.asks().filter(|a| a.0 == *link).map(|a| (a.1, a.2.to_vec())).collect();
                        assert!(
                            got == want,
                            "monitor: frames: server {server} link {link}: the asks taken are not the frame's, in their legal form"
                        );
                        if again {
                            self.counts.legal_again += 1;
                        }
                    }
                    for (l, flags, body) in node.asks() {
                        // A member's group record is no write nor call.
                        if l != *link || wire::system::is_system_ask(body) {
                            continue;
                        }
                        let a = wire::ask::ask(flags, body, &mut self.keys).expect("an ask taken reads");
                        match r {
                            Role::Member if matches!(a.kind, AskKind::Write | AskKind::Call) => {
                                life.hops.insert(key_of(&a));
                            }
                            Role::Member => {}
                            // A path call is open as a write is, and a root
                            // call too, until its end's answer leaves.
                            Role::Client if matches!(a.kind, AskKind::Write | AskKind::Hint | AskKind::Call) => {
                                read_now.insert((l, a.ask));
                                if a.kind == AskKind::Write {
                                    fresh.insert(key_of(&a));
                                }
                                let (key, data) = (key_of(&a), data(&a));
                                let o = Open { time_left: a.time_left, forwarded: None, thread, key, data };
                                assert!(
                                    life.open.insert((l, a.ask), o).is_none(),
                                    "monitor: node-asks: server {server} link {l} read ask {} twice",
                                    a.ask
                                );
                                self.counts.asks += 1;
                            }
                            Role::Client => {}
                        }
                    }
                }
            }
            Seen::Tick { ms } => {
                if let Some((link, (n, _))) = of.due.iter().find(|(_, d)| !d.1) {
                    panic!("monitor: world: server {server} link {link}: {n} bytes handed out had no `Sent` before the tick");
                }
                of.due.clear();
                let now = *ms;
                of.now = Some(now);
                for o in life.open.values_mut().filter(|o| o.thread == thread) {
                    if o.forwarded == Some(None) {
                        o.forwarded = Some(Some(now));
                    }
                }
            }
            Seen::HandIn { bytes } => {
                let mut r = wire::num::Reader::new(bytes);
                while !r.is_done() {
                    let link = r.u32().expect("a hand-in Node took reads");
                    let verb = r.u8().expect("a hand-in Node took reads");
                    let flags = r.u8().expect("a hand-in Node took reads");
                    let len = r.u32().expect("a hand-in Node took reads");
                    let body = r.take(u64::from(len)).expect("a hand-in Node took reads");
                    if verb == HAND_IN_VERB {
                        // A run's hand-in: each write is open until its
                        // kind 9 item.
                        let h = wire::hand::read(body, &mut self.keys).expect("a run's hand-in Node took reads");
                        let head = h.head();
                        for w in h.writes() {
                            assert!(
                                life.hands.insert((head.link, head.ask, w.number)),
                                "monitor: node-asks: server {server} took write {} of the run of call {} on link {} twice",
                                w.number,
                                head.ask,
                                head.link
                            );
                            self.counts.hand_writes += 1;
                        }
                        continue;
                    }
                    let a = wire::ask::ask(flags, body, &mut self.keys).expect("an own ask Node took reads");
                    if a.kind == AskKind::Write {
                        fresh.insert(key_of(&a));
                    }
                    // An own call, a handler's nested call, is open until
                    // its kind 9 as an own write is.
                    if matches!(a.kind, AskKind::Write | AskKind::Hint | AskKind::Call) {
                        let (key, data) = (key_of(&a), data(&a));
                        let o = Open { time_left: a.time_left, forwarded: None, thread, key, data };
                        assert!(
                            life.open.insert((LOCAL | link, a.ask), o).is_none(),
                            "monitor: node-asks: server {server} local link {link} read own ask {} twice",
                            a.ask
                        );
                        self.counts.own_asks += 1;
                    }
                }
            }
            Seen::Log { .. } | Seen::Other => {}
        }

        // What the step sent.
        for (link, f) in &out.frames {
            let to_directory = *link & kernel::DIRECTORY != 0;
            if role(*link).is_some() || to_directory {
                *of.handed.entry(*link).or_insert(0) += crate::num::len64(f);
            }
            let read = frame::read(f, frame::CAP).unwrap_or_else(|r| {
                panic!("monitor: frames: server {server} sent link {link} a frame that does not read: {r:?}")
            });
            assert!(
                read.head.version == frame::VERSION,
                "monitor: frames: server {server} sent a frame of version {}",
                read.head.version
            );
            let r = role(*link);
            for m in read.messages() {
                match m.verb {
                    ANSWER => {
                        let a = answer(m.flags, m.body, &mut self.keys).unwrap_or_else(|e| {
                            panic!("monitor: frames: server {server} sent an ANSWER that does not read: {e:?}")
                        });
                        assert!(
                            a.code != MOVED || a.moved_to.is_some(),
                            "monitor: frames: server {server} sent `moved` with no `where`"
                        );
                        if r == Some(Role::Client) {
                            codes.push(a.code);
                            let o = life.open.remove(&(*link, a.ask));
                            assert!(
                                o.is_some(),
                                "monitor: node-asks: server {server} answered ask {} on link {link}, which is not open",
                                a.ask
                            );
                            self.counts.answers += 1;
                            if let Some(o) = o.filter(|_| a.code == DISK_FULL) {
                                assert!(
                                    o.data,
                                    "monitor: disk-full: server {server} link {link}: ask {} refused disk-full is not a write with a change but a remove",
                                    a.ask
                                );
                                self.disk_full += u32::from(o.forwarded.is_none());
                            }
                        } else if r == Some(Role::Member) && a.code == DISK_FULL {
                            self.disk_full += 1;
                        }
                    }
                    // A group record for the home group's leader, on a
                    // member link alone (SHAPES 7.5).
                    ASK if r != Some(Role::Client) && wire::system::is_system_ask(m.body) => {
                        reads(server, "a group record's ASK", wire::system::system_ask(m.flags, m.body));
                    }
                    ASK => {
                        let a = wire::ask::ask(m.flags, m.body, &mut self.keys).unwrap_or_else(|e| {
                            panic!("monitor: frames: server {server} sent an ASK that does not read: {e:?}")
                        });
                        if r == Some(Role::Member) && matches!(a.kind, AskKind::Write | AskKind::Call) {
                            let k = key_of(&a);
                            // The ask it copies: read in this step, or, on
                            // a thread of several, held for a lapse since a
                            // step before.
                            let mine = |o: &Open| o.thread == thread && o.key == k;
                            let held = self.split && life.open.values().any(mine);
                            assert!(
                                !life.hops.contains(&k) || fresh.contains(&k) || held,
                                "monitor: frames: server {server} sent on member link {link} an ask that came on one (one member hop): {k:?}, kind {:?}, after {input:?}",
                                a.kind
                            );
                            assert!(
                                life.forwarded.insert(k),
                                "monitor: frames: server {server} sent on member link {link} a copy it forwarded before (forwarded once): {k:?}, after {input:?}"
                            );
                            let now = |at: &(u32, u64)| read_now.contains(at) || (self.split && at.0 & LOCAL == 0);
                            for (_, o) in life.open.iter_mut().filter(|(at, o)| now(at) && mine(o)) {
                                o.forwarded = Some(of.now);
                                self.counts.forwards += 1;
                            }
                        }
                    }
                    SNAP => reads(server, "a SNAP", wire::flow::snap(m.flags, m.body, &mut self.keys)),
                    DELTA => reads(server, "a DELTA", wire::flow::delta(m.body, &mut self.keys)),
                    END => reads(server, "an END", wire::flow::end(m.body)),
                    PING => reads(server, "a PING", ping(m.flags, m.body)),
                    // A server's announcements, on its directory links
                    // alone (spec/HEAL.md 2.13).
                    frame::ANNOUNCE | frame::WITHDRAW if to_directory => {
                        reads(server, "a directory message", wire::link_heal::read(m.verb, m.flags, m.body));
                    }
                    // A quiet copy's `QUIET`, read as Raft's verbs are, on
                    // member links alone (spec/HEAL.md 5.1, `quiet`).
                    frame::QUIET if r != Some(Role::Client) => {
                        reads(
                            server,
                            "a QUIET",
                            wire::raft_heal::read(frame::QUIET, m.flags, m.body, wire::raft::MOST),
                        );
                    }
                    // Node's own Raft talks on member links alone, each
                    // verb read strictly, each batch too (spec/SHELL.md
                    // 5.1).
                    v if wire::raft::is_raft(v) => {
                        assert!(
                            r != Some(Role::Client),
                            "monitor: frames: server {server} sent Raft verb {v:#x} on client link {link}"
                        );
                        let rv = wire::raft::read(v, m.flags, m.body, wire::raft::MOST).unwrap_or_else(|e| {
                            panic!("monitor: frames: server {server} sent Raft verb {v:#x} that does not read: {e:?}")
                        });
                        let h = rv.head();
                        let asks =
                            matches!(&rv, wire::raft::Raft::Append(a) if a.fields.kind == wire::raft::Kind::ReadIndex);
                        self.raft_heads.push((*link, h.from, h.to, asks));
                        if let wire::raft::Raft::Append(a) = rv {
                            for e in a.entries().filter_map(|e| e.data.batch()) {
                                let _ = wire::batch::read(e, &mut self.keys).unwrap_or_else(|e| {
                                    panic!("monitor: frames: server {server} sent a batch that does not read: {e:?}")
                                });
                            }
                        }
                    }
                    v => panic!("monitor: frames: server {server} sent verb {v:#x}"),
                }
            }
        }
        for (_, _, batch) in &out.proposals {
            let _ = wire::batch::read(batch, &mut self.keys).unwrap_or_else(|e| {
                panic!("monitor: frames: server {server} proposed a batch that does not read: {e:?}")
            });
        }
        // Each batch Node writes into its journal.
        for row in &out.rows {
            if let kernel::RowBody::Entry { batch, .. } = &row.body {
                if !batch.is_empty() {
                    let _ = wire::batch::read(batch, &mut self.keys).unwrap_or_else(|e| {
                        panic!("monitor: frames: server {server} wrote a batch that does not read: {e:?}")
                    });
                }
            }
        }
        for (link, _) in &out.closed {
            life.open.retain(|(l, _), o| l != link || o.thread != thread);
            of.link_gone(*link);
        }
        if let Seen::Tick { .. } = input {
            let now = of.now.unwrap_or(0);
            for ((l, n), o) in life.open.iter().filter(|(_, o)| o.thread == thread) {
                if let Some(Some(base)) = o.forwarded {
                    assert!(
                        base + o.time_left > now,
                        "monitor: node-asks: server {server} link {l}: forwarded ask {n} has no answer at its deadline, {} ms",
                        base + o.time_left
                    );
                }
            }
        }
        let mut peers = BTreeSet::new();
        for peer in of.members.values() {
            assert!(peers.insert(*peer), "monitor: frames: server {server} holds two member links up to one peer");
        }
        assert!(node.faults().is_empty(), "monitor: flow: server {server}: {}", fault_text(node));
        for code in codes {
            self.refusal(code);
        }
    }
}

/// Server `server` sent `what`, which must read.
fn reads<T, E: core::fmt::Debug>(server: u32, what: &str, read: Result<T, E>) {
    if let Err(e) = read {
        panic!("monitor: frames: server {server} sent {what} that does not read: {e:?}");
    }
}

fn fault_text(node: &Node) -> String {
    format!("{:?}", node.faults())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::full::{FullConfig, FullWorld};
    use alloc::vec;

    /// A step of `server` on `input` that sent `frames`, on a Node with no
    /// fault; every link a client's.
    fn step(m: &mut Monitor, server: u32, input: &Seen<'_>, frames: Vec<(u32, Vec<u8>)>) {
        let w = FullWorld::new(FullConfig::SOLO);
        let out = NodeOut { frames, ..NodeOut::default() };
        m.step((server, 0), input, false, &out, w.node(0, 0).expect("a server up"), &|_| Some(Role::Client));
    }

    /// A step of `server` whose copy of group `g` of resource 7 is seen,
    /// after it, at `applied` and leading in `term` or not, its log
    /// holding `data` at each index.
    fn seen(m: &mut Monitor, server: u32, g: u16, (applied, term, leads): (u64, u64, bool), data: &[u8]) {
        let v = kernel::CopyView { term, leader: None, leads, commit: applied, applied, told: (term, None) };
        let entry = |_: ([u8; 16], u16), _: u64| Some((1, data));
        let _ = m.copies(server, &[(([7; 16], g), v)], &entry, &[], &[], &|_| u64::MAX);
    }

    /// `raft`: copies of a group that apply other entries at one index fail
    /// the seed, at the apply that differs from the first, as read from
    /// Node's view of its copies and its log as written.
    #[test]
    #[should_panic(expected = "monitor: raft: group 0, server 2 applied a different entry at index 1")]
    fn raft_fails_two_copies_that_apply_other_entries_at_one_index() {
        let mut m = Monitor::default();
        seen(&mut m, 0, 0, (1, 1, false), b"a");
        seen(&mut m, 1, 0, (1, 1, false), b"a");
        seen(&mut m, 2, 0, (1, 1, false), b"b");
    }

    /// `raft`: a copy that applies an index past the next any copy applied
    /// fails the seed. The world feeds a copy's applies in order, so the
    /// model's check is read on its own.
    #[test]
    #[should_panic(expected = "monitor: raft: group 0, server 0 applied index 2 but only 0 are known")]
    fn raft_fails_an_apply_past_the_next_index() {
        RaftMonitor::default().applies(0, 0, 2, 1);
    }

    /// `raft`: two copies leading one group in one term fail the seed. In
    /// the world `one-leader` names them first, from the same views, so
    /// the model's check is read on its own.
    #[test]
    #[should_panic(expected = "monitor: raft: group 1 has two leaders in term 3: 1 and 2")]
    fn raft_fails_two_leaders_in_one_term() {
        let mut r = RaftMonitor::default();
        r.leads(1, 3, 1);
        r.leads(1, 3, 2);
    }

    /// A copy's view as `one-leader` reads it, forged: its term and role.
    fn view(term: u64, leads: bool) -> kernel::CopyView {
        kernel::CopyView { term, leader: None, leads, commit: 0, applied: 0, told: (term, None) }
    }

    /// An entry row of group 1, forged.
    fn row(chain: u64, index: u64, term: u64, batch: &[u8]) -> kernel::Row {
        let group = wire::tape::Group { resource: [7; 16], group: 1 };
        kernel::Row { chain, group, body: kernel::RowBody::Entry { index, term, batch: batch.to_vec() } }
    }

    /// `one-leader` (spec/SHELL.md 5.1): its bite, on forged views, before
    /// `raft` reads them.
    #[test]
    #[should_panic(expected = "monitor: one-leader: group 1 has two leaders in term 3: servers 0 and 1")]
    fn one_leader_fails_two_copies_that_lead_one_group_in_one_term() {
        let mut m = Monitor::default();
        m.one_leader(0, &[(([7; 16], 1), view(3, true))], &[]);
        m.one_leader(1, &[(([7; 16], 1), view(2, false))], &[]);
        m.one_leader(2, &[(([7; 16], 1), view(4, true))], &[]);
        m.one_leader(1, &[(([7; 16], 1), view(3, true))], &[]);
    }

    #[test]
    #[should_panic(
        expected = "monitor: one-leader: server 2 wrote index 5 of group 1 in term 3 with a batch another row"
    )]
    fn one_leader_fails_two_rows_of_one_index_and_term_with_other_batches() {
        let mut m = Monitor::default();
        m.one_leader(0, &[], &[row(1, 5, 3, b"a"), row(2, 5, 4, b"b")]);
        m.one_leader(1, &[], &[row(1, 5, 3, b"a")]);
        m.one_leader(2, &[], &[row(9, 5, 3, b"c")]);
    }

    /// `world`: a turn phase 8 gave is paid only by a take; one with no
    /// take by the server's next tick fails the seed.
    #[test]
    #[should_panic(expected = "monitor: world: server 0: phase 8 gave a turn at tick 3, and no take came by tick 4")]
    fn world_fails_a_turn_given_with_no_take_by_the_next_tick() {
        let mut m = Monitor::default();
        m.woke(0, 3);
        m.asked(0, true, 3);
        m.turn_due(0, 4);
    }

    /// `world`: a turn still owed at the end of a seed fails it.
    #[test]
    #[should_panic(expected = "monitor: world: server 1: phase 8 gave a turn at tick 9, and no take came by the end")]
    fn world_fails_a_turn_still_owed_at_the_end() {
        let mut m = Monitor::default();
        m.woke(1, 9);
        m.asked(1, true, 9);
        m.turns_ran();
    }

    /// `world`: a wake still owed at the end of a seed fails it, as a life
    /// the heal starts left one before the heal waited for every turn.
    #[test]
    #[should_panic(
        expected = "monitor: world: server 0: Node woke its main thread at tick 400, and no turn came by the end"
    )]
    fn world_fails_a_wake_still_owed_at_the_end() {
        let mut m = Monitor::default();
        m.woke(0, 400);
        m.turns_ran();
    }

    /// `world`: the first take after phase 8's yes pays the turn, once; a
    /// take with no turn owed pays nothing, and a crash drops a turn owed.
    #[test]
    fn world_counts_a_turn_by_its_first_take() {
        let mut m = Monitor::default();
        m.took(0, false);
        m.woke(0, 3);
        m.asked(0, true, 3);
        m.took(0, false);
        m.took(0, false);
        m.turn_due(0, 4);
        m.turns_ran();
        assert_eq!((m.counts.turns, m.last_owed(0, 4)), (1, Some(3)));
        m.woke(0, 5);
        m.asked(0, true, 5);
        m.life_ends(0);
        m.turn_due(0, 7);
        m.turns_ran();
        assert_eq!((m.counts.turns, m.last_owed(0, 7)), (1, None));
    }

    /// `turn`: a woken turn's first take that gave nothing and let no row
    /// go is red, unless a take outside a turn came since the wake; a take
    /// with no turn owed may give nothing.
    #[test]
    #[should_panic(expected = "monitor: turn: server 0 woke to nothing: its turn's first take gave nothing")]
    fn turn_fails_a_woken_take_that_gave_nothing() {
        let mut m = Monitor::default();
        m.woke(0, 1);
        m.took(0, false);
        m.asked(0, true, 1);
        m.took(0, true);
        m.took(0, true);
        m.woke(0, 3);
        m.asked(0, true, 3);
        m.took(0, true);
    }

    /// The readers' check at `finish` reads the last tick a wake was owed
    /// a turn: the tick it was set, each server tick that found it still
    /// owed, and the end while it is owed; a take pays it.
    #[test]
    fn a_wake_counts_as_owed_until_a_take_pays_it() {
        let mut m = Monitor::default();
        assert_eq!(m.last_owed(0, 9), None);
        m.woke(0, 2);
        assert_eq!(m.last_owed(0, 9), Some(9), "owed at the end");
        m.turn_due(0, 3);
        m.asked(0, true, 3);
        m.lives.get_mut(&0).expect("a life").last_owed = None;
        m.turn_due(0, 3);
        assert_eq!(m.last_owed(0, 9), Some(9), "a turn given, not yet run");
        m.took(0, false);
        assert_eq!(m.last_owed(0, 9), Some(3), "the server tick that found it owed");
        m.turn_due(0, 4);
        assert_eq!(m.last_owed(0, 9), Some(3), "nothing owed at tick 4");
    }

    /// `node-asks`: a forwarded ask still open at the first `Tick` at or
    /// past its deadline fails the seed, and not at a tick before it.
    #[test]
    #[should_panic(
        expected = "monitor: node-asks: server 0 link 5: forwarded ask 7 has no answer at its deadline, 140 ms"
    )]
    fn node_asks_fails_a_forwarded_ask_open_at_its_deadline() {
        let mut m = Monitor::default();
        let o = Open { time_left: 40, forwarded: Some(Some(100)), thread: 0, key: (0, 0, 0, 0), data: true };
        m.lives.entry(0).or_default().open.insert((5, 7), o);
        step(&mut m, 0, &Seen::Tick { ms: 139 }, Vec::new());
        step(&mut m, 0, &Seen::Tick { ms: 140 }, Vec::new());
    }

    /// A frame of one write's `ASK`: stream 2^40, number 1, copy 0, call
    /// id 1, the key [`own`] makes too.
    fn forward() -> Vec<u8> {
        let mut f = Vec::new();
        frame::begin(&mut f);
        f.extend_from_slice(&own(0)[4..]);
        frame::seal(&mut f, frame::VERSION, &[]).expect("a frame seals");
        f
    }

    /// `frames`: a copy a Node sends on a member link twice in a life fails
    /// the seed: a client's copy is forwarded once.
    #[test]
    #[should_panic(
        expected = "monitor: frames: server 0 sent on member link 5 a copy it forwarded before (forwarded once)"
    )]
    fn frames_fails_a_copy_forwarded_twice() {
        let f = forward();
        let w = FullWorld::new(FullConfig::SOLO);
        let mut m = Monitor::default();
        let out = NodeOut { frames: vec![(5, f)], ..NodeOut::default() };
        let node = w.node(0, 0).expect("a server up");
        m.step((0, 0), &Seen::Other, false, &out, node, &|_| Some(Role::Member));
        m.step((0, 0), &Seen::Other, false, &out, node, &|_| Some(Role::Member));
    }

    /// `node-asks`: an `ANSWER` on a client link to an ask Node never read
    /// fails the seed.
    #[test]
    #[should_panic(expected = "monitor: node-asks: server 0 answered ask 7 on link 5, which is not open")]
    fn node_asks_fails_an_answer_to_an_ask_not_open() {
        let mut m = Monitor::default();
        step(&mut m, 0, &Seen::Other, vec![(5, answered(7, 142, None))]);
    }

    /// A frame of one `ANSWER` to ask `ask` with `code`.
    fn answered(ask: u64, code: u8, retry_after: Option<u64>) -> Vec<u8> {
        let mut f = Vec::new();
        frame::begin(&mut f);
        let a = wire::answer::Answer {
            ask,
            stage: 0,
            code,
            version: None,
            skipped: false,
            retry_after,
            moved_to: None,
            current: None,
            reason: None,
            result: None,
            methods: 0,
            check: None,
            home: None,
        };
        wire::answer::put_answer(&mut f, &a).expect("an ANSWER writes");
        frame::seal(&mut f, frame::VERSION, &[]).expect("a frame seals");
        f
    }

    /// An own ask's entry in a hand-in: local link 0, then a write's whole
    /// `ASK` message, ask `ask`.
    fn own(ask: u64) -> Vec<u8> {
        let mut f = 0u32.to_le_bytes().to_vec();
        let head = wire::ask::AskHead {
            ask,
            kind: AskKind::Write,
            resource: [7; 16],
            check: None,
            stream: 1 << 40,
            number: 1,
            floor: 1,
            copy: 0,
            call_id: 1,
            time_left: 40,
            before: 0,
            stage: 0,
            path: wire::ask::NO_PATH,
            count: 1,
        };
        let at = wire::ask::begin_ask(&mut f, &head);
        let mut v = Vec::new();
        wire::value::put_value(&mut v, &wire::value::Value::Int(1));
        let row = [wire::change::Step::Text("p0"), wire::change::Step::Text("r")];
        let none = wire::ask::Guard::None;
        wire::ask::put_ask_write(&mut f, wire::change::Type::Update, &row, &[], None, Some(&v), none);
        frame::end_message(&mut f, at, 0).expect("an ASK ends");
        f
    }

    /// `node-asks` on own asks: one is open from its hand-in until its kind
    /// 9 item is taken, and counts in `open_asks`.
    #[test]
    fn node_asks_holds_an_own_ask_open_until_its_kind_9_is_taken() {
        let mut m = Monitor::default();
        let hand = [own(3), own(4)].concat();
        step(&mut m, 0, &Seen::HandIn { bytes: &hand }, Vec::new());
        assert_eq!(m.open_asks(0), [(LOCAL, 3), (LOCAL, 4)]);
        // Its deadline's tick does not end it: its answer waits for a take.
        step(&mut m, 0, &Seen::Tick { ms: 1000 }, Vec::new());
        m.took_answer(0, (0, 4, 0), DONE);
        assert_eq!(m.open_asks(0), [(LOCAL, 3)]);
        assert_eq!((m.counts.own_asks, m.counts.own_answers), (2, 1));
    }

    /// `node-asks`: a kind 9 item for an own ask not open fails the seed.
    #[test]
    #[should_panic(expected = "monitor: node-asks: server 0 answered own ask 3 on local link 0, which is not open")]
    fn node_asks_fails_a_kind_9_for_an_own_ask_not_open() {
        let mut m = Monitor::default();
        let hand = own(3);
        step(&mut m, 0, &Seen::HandIn { bytes: &hand }, Vec::new());
        m.took_answer(0, (0, 3, 0), DONE);
        m.took_answer(0, (0, 3, 0), DONE);
    }

    /// A run's hand-in's entry in call 1: local link 0, verb 0, flags 0,
    /// then the hand-in, of the call `ask` on client link 9, with one write
    /// numbered each of `numbers`.
    fn hand(ask: u64, numbers: &[u64]) -> Vec<u8> {
        let mut b = Vec::new();
        let head = wire::hand::Head { resource: [7; 16], group: 0, link: 9, ask };
        wire::hand::put_hand_in(&mut b, &head, wire::hand::Outcome::Goes, crate::num::len64(numbers));
        for &n in numbers {
            wire::hand::put_number(&mut b, n);
            let row = [wire::change::Step::Text("p0"), wire::change::Step::Text("r")];
            let mut v = Vec::new();
            wire::value::put_value(&mut v, &wire::value::Value::Int(1));
            let none = wire::ask::Guard::None;
            wire::ask::put_ask_write(&mut b, wire::change::Type::Update, &row, &[], None, Some(&v), none);
        }
        let len = u32::try_from(b.len()).expect("a small hand-in").to_le_bytes();
        [&0u32.to_le_bytes()[..], &[HAND_IN_VERB, 0], &len, &b].concat()
    }

    /// `node-asks` on a run's writes: each is open from its hand-in until
    /// its kind 9 item, numbered, is taken, and keeps its call's ask in
    /// `open_asks`; an own ask beside it in one call 1 is read as before.
    #[test]
    fn node_asks_holds_a_run_s_write_open_until_its_numbered_kind_9() {
        let mut m = Monitor::default();
        let call1 = [own(3), hand(5, &[1, 2])].concat();
        step(&mut m, 0, &Seen::HandIn { bytes: &call1 }, Vec::new());
        assert_eq!(m.open_asks(0), [(LOCAL, 3), (9, 5), (9, 5)]);
        m.took_answer(0, (9, 5, 2), DONE);
        m.took_answer(0, (0, 3, 0), DONE);
        assert_eq!(m.open_asks(0), [(9, 5)]);
        assert_eq!((m.counts.hand_writes, m.counts.hand_answers, m.counts.own_asks), (2, 1, 1));
    }

    /// `node-asks`: a numbered kind 9 item for a write no hand-in holds
    /// open fails the seed.
    #[test]
    #[should_panic(
        expected = "monitor: node-asks: server 0 answered write 1 of the run of call 5 on link 9, which no hand-in holds open"
    )]
    fn node_asks_fails_a_kind_9_for_a_run_s_write_not_open() {
        let mut m = Monitor::default();
        let call1 = hand(5, &[1]);
        step(&mut m, 0, &Seen::HandIn { bytes: &call1 }, Vec::new());
        m.took_answer(0, (9, 5, 1), DONE);
        m.took_answer(0, (9, 5, 1), DONE);
    }

    /// An own root call's entry in a hand-in: local link 0, then a call's
    /// whole `ASK` message, ask `ask`, with no row step.
    fn own_call(ask: u64) -> Vec<u8> {
        let mut f = 0u32.to_le_bytes().to_vec();
        let head = wire::ask::AskHead {
            ask,
            kind: AskKind::Call,
            resource: [7; 16],
            check: None,
            stream: 1 << 40,
            number: 0,
            floor: 0,
            copy: 0,
            call_id: 1,
            time_left: 40,
            before: 0,
            stage: 0,
            path: wire::ask::NO_PATH,
            count: 0,
        };
        let at = wire::ask::begin_ask(&mut f, &head);
        let mut v = Vec::new();
        wire::value::put_value(&mut v, &wire::value::Value::Int(1));
        wire::ask::put_call(&mut f, "m", &v);
        frame::end_message(&mut f, at, 0).expect("an ASK ends");
        f
    }

    /// `node-asks` on an own call: open from its hand-in until its kind 9
    /// item, number 0, is taken; and a root call's end, a hand-in of group
    /// "none", holds no write open.
    #[test]
    fn node_asks_holds_an_own_call_open_until_its_kind_9() {
        let mut m = Monitor::default();
        let mut end = Vec::new();
        wire::hand::put_hand_in(&mut end, &wire::hand::Head::of_no_group(9, 5), wire::hand::Outcome::Ended(&[2]), 0);
        let len = u32::try_from(end.len()).expect("a small hand-in").to_le_bytes();
        let call1 = [own_call(3), [&0u32.to_le_bytes()[..], &[HAND_IN_VERB, 0], &len, &end].concat()].concat();
        step(&mut m, 0, &Seen::HandIn { bytes: &call1 }, Vec::new());
        assert_eq!(m.open_asks(0), [(LOCAL, 3)]);
        m.took_answer(0, (0, 3, 0), DONE);
        assert_eq!(m.open_asks(0), []);
        assert_eq!((m.counts.own_asks, m.counts.own_answers, m.counts.hand_writes), (1, 1, 0));
    }

    /// `frames`: a key that came on a member link and goes out on one fails
    /// the seed (one member hop).
    #[test]
    #[should_panic(
        expected = "monitor: frames: server 0 sent on member link 5 an ask that came on one (one member hop)"
    )]
    fn frames_fails_an_ask_sent_on_a_member_link_after_it_came_on_one() {
        let w = FullWorld::new(FullConfig::SOLO);
        let mut m = Monitor::default();
        m.lives.entry(0).or_default().hops.insert((1 << 40, 1, 0, 1));
        let out = NodeOut { frames: vec![(5, forward())], ..NodeOut::default() };
        m.step((0, 0), &Seen::Other, false, &out, w.node(0, 0).expect("a server up"), &|_| Some(Role::Member));
    }

    /// `frames`: the same key read in the step from a hand-in may go out on a
    /// member link, though it came on one before: two lives of one deriver's
    /// name write the same streams and may make the same key (the
    /// configuration `two`).
    #[test]
    fn frames_lets_a_hand_in_forward_a_key_that_came_on_a_member_link() {
        let w = FullWorld::new(FullConfig::SOLO);
        let mut m = Monitor::default();
        m.lives.entry(0).or_default().hops.insert((1 << 40, 1, 0, 1));
        let hand = own(3);
        let out = NodeOut { frames: vec![(5, forward())], ..NodeOut::default() };
        m.step((0, 0), &Seen::HandIn { bytes: &hand }, false, &out, w.node(0, 0).expect("a server up"), &|_| {
            Some(Role::Member)
        });
        assert_eq!(m.lives[&0].forwarded.len(), 1);
    }

    /// A forged run of one step of server 0: client ask 1 open on link 5,
    /// data as `data` says and forwarded or not, then a step that answers
    /// it `disk-full` on a link of `role`. Gives the refusals counted as
    /// the server's own.
    fn refused(data: bool, forwarded: bool, role: Role) -> u32 {
        let w = FullWorld::new(FullConfig::SOLO);
        let mut m = Monitor::default();
        let o = Open { time_left: 40, forwarded: forwarded.then_some(None), thread: 0, key: (1 << 40, 1, 0, 1), data };
        m.lives.entry(0).or_default().open.insert((5, 1), o);
        let out = NodeOut { frames: vec![(5, answered(1, DISK_FULL, Some(1_000)))], ..NodeOut::default() };
        m.step((0, 0), &Seen::Other, false, &out, w.node(0, 0).expect("a server up"), &|_| Some(role));
        m.disk_full
    }

    /// `disk-full` (1): a remove refused `disk-full` fails the seed.
    #[test]
    #[should_panic(
        expected = "monitor: disk-full: server 0 link 5: ask 1 refused disk-full is not a write with a change but a remove"
    )]
    fn disk_full_fails_a_remove_refused_disk_full() {
        let _ = refused(false, false, Role::Client);
    }

    /// The same run put right: a write that is data. Its refusal counts
    /// for (2) as the server's own unless it forwarded the ask; one on a
    /// member link always does.
    #[test]
    fn disk_full_takes_a_write_that_is_data_and_counts_the_server_s_own_refusals() {
        assert_eq!((refused(true, false, Role::Client), refused(true, true, Role::Client)), (1, 0));
        assert_eq!(refused(false, false, Role::Member), 1);
    }
}
