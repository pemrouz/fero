//! Growth, healing and the hand-back, the kernel's half (spec/HEAL.md
//! 2.4, 2.5 and 2.6, "As built in the kernel"): the step a group's leader
//! takes to keep its group on three live machines and to hand its
//! leadership on, and the preferred member's ask for it.
//!
//! - [`Heal`]: one for each group this copy leads, made when it gains the
//!   leadership ([`Heal::lead`]) and dropped when it loses it. Its step
//!   reads the group's state and the facts Node holds ([`Facts`]) and gives
//!   at most one change ([`Out`]), and none for the group's log while one
//!   is in flight. After healing's changes it hands the leadership to a
//!   lead hint's machine or to the preferred member that asked for it.
//! - [`Codes`]: the code hashes each machine said it can run, by server
//!   number, kept beside the table of machines; a pick and an add take only
//!   a machine that can run one of the resource's allowed hashes.
//! - [`Pull`]: one for each copy of a group, led or not: the preferred
//!   member's ask for the leadership, once it has been live and caught up
//!   for `settle.ms`, through a place from the front's count.
//! - [`Cap`]: the front thread's count of the places its server's copies
//!   hold, at most the cap, granted busiest first.
//!
//! Each is pure state: facts and the time go in, a change comes out, so a
//! step replays from its inputs alone. Each change is a config entry, a
//! placement entry, an ask of the home group, a dial or a transfer; three
//! rules hold by that structure and have no switch: a promotion, a removal
//! and a surplus removal are each a config entry (`healing-self.5`, `.9`,
//! `.13`).
//!
//! Node does not call it yet: step HT owns Node's files until it ends, so
//! the wiring waits for it (HEAL 6).

use alloc::collections::BinaryHeap;
use alloc::vec::Vec;

use rule::rule;
use wire::num::{ix, len64};

use crate::full;
use crate::home::{Home, Own};
use crate::members::{Machine, Machines, DRAINING, RETIRING};
use crate::stop::{self, sites};
use crate::version;

/// The index of a change Node has not told the index of yet: in flight
/// until [`Heal::proposed`] or [`Heal::dropped`].
const PENDING: u64 = u64::MAX;

/// The most gone hints kept; the oldest goes first.
const HINTS: u64 = 16;

/// The step's times, in milliseconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Opts {
    /// `evict.after`: a pick or an add takes only a machine the leader's
    /// own link reached within it (`healing-self.16`).
    pub evict_ms: u64,
    /// How recent a follower's last answer must be for it to answer now:
    /// two heartbeat intervals (HEAL 2.4, "Answering now").
    pub answer_ms: u64,
    /// How long a record ask or a dial waits before it is asked again: a
    /// dial's time.
    pub again_ms: u64,
    /// `settle.ms`: how long the preferred member must want the leadership
    /// at every step before it asks for it (`handback.1`; 30 s by default).
    pub settle_ms: u64,
    /// `won`: `election.ms` plus the most of Raft's jitter. A place held
    /// this long since its grant is returned (`handback.4`); a leader keeps
    /// a hand-back ask at most half this long, so a transfer it starts
    /// reaches its asker while the place is held (HEAL 2.6, "Why half of
    /// `won`"), and gives no transfer within it of the last.
    pub won_ms: u64,
}

/// The code hashes each machine said it can run, by server number: from
/// its `HELLO` and from each directory listing (HEAL 2.13, 2.14); and when
/// a directory's listing last named each machine.
#[derive(Clone, Debug, Default)]
pub struct Codes {
    rows: Vec<Vec<u8>>,
    /// When a listing last named each machine, by server number;
    /// [`NEVER`] for one no listing named.
    listed: Vec<u64>,
    /// What each machine's `HELLO` of the life it runs now said of the
    /// versions it speaks and the fold versions it runs (HEAL 2.14), by
    /// server number; forgotten when its link closes.
    words: Vec<Word>,
}

/// What one machine said of its versions, from a `HELLO` of its life now.
#[derive(Clone, Debug, Default)]
struct Word {
    /// Whether it said anything since its link last closed.
    said: bool,
    lowest: u8,
    highest: u8,
    folds: Vec<(u64, u64)>,
}

/// A machine no directory's listing named.
const NEVER: u64 = u64::MAX;

impl Codes {
    /// A table that knows no machine's hashes.
    #[must_use]
    pub fn new() -> Codes {
        Codes::default()
    }

    /// Machine `n` said it can run `hashes`, 16 bytes each, back to back:
    /// they replace what it said before.
    pub fn said(&mut self, n: u32, hashes: &[u8]) {
        if self.rows.get(ix(n)).is_none() {
            self.rows.resize_with(ix(n) + 1, Vec::new);
        }
        let row = &mut self.rows[ix(n)];
        row.clear();
        row.extend_from_slice(hashes);
    }

    /// A directory's listing named machine `n` at `now`, saying it can run
    /// `hashes`, 16 bytes each, back to back: they replace what it said
    /// before.
    pub fn listed(&mut self, n: u32, hashes: &[u8], now: u64) {
        self.said(n, hashes);
        if self.listed.get(ix(n)).is_none() {
            self.listed.resize(ix(n) + 1, NEVER);
        }
        self.listed[ix(n)] = now;
    }

    /// When a directory's listing last named machine `n`; none for one no
    /// listing named.
    #[must_use]
    pub fn listed_at(&self, n: u32) -> Option<u64> {
        self.listed.get(ix(n)).copied().filter(|&at| at != NEVER)
    }

    /// Whether machine `n` said it can run one of `allowed`, 16 bytes
    /// each, back to back. False for a machine that said nothing.
    #[must_use]
    pub fn runs(&self, n: u32, allowed: &[u8]) -> bool {
        // Compared as arrays of 16 bytes, two words, not as slices, which
        // would call `memcmp` for each.
        let allowed = allowed.as_chunks::<16>().0;
        self.rows.get(ix(n)).is_some_and(|said| said.as_chunks::<16>().0.iter().any(|h| allowed.contains(h)))
    }

    /// Machine `n`'s `HELLO` of the life it runs now said it speaks
    /// resource versions `lowest` to `highest` and runs the fold versions
    /// `folds` (HEAL 2.14): they replace what it said before.
    pub fn spoke(&mut self, n: u32, lowest: u8, highest: u8, folds: &[(u64, u64)]) {
        if self.words.get(ix(n)).is_none() {
            self.words.resize_with(ix(n) + 1, Word::default);
        }
        let w = &mut self.words[ix(n)];
        w.said = true;
        w.lowest = lowest;
        w.highest = highest;
        w.folds.clear();
        w.folds.extend_from_slice(folds);
    }

    /// Machine `n`'s link closed: what it said of its versions is
    /// forgotten, so a copy that is down holds a raise (HEAL 2.14, the
    /// format model's `now`).
    pub fn down(&mut self, n: u32) {
        if let Some(w) = self.words.get_mut(ix(n)) {
            w.said = false;
        }
    }

    /// Whether machine `n` said, since its link last opened, that it
    /// speaks resource version `v`; version 0 every machine speaks.
    #[must_use]
    pub fn speaks(&self, n: u32, v: u8) -> bool {
        v == 0 || self.words.get(ix(n)).is_some_and(|w| w.said && w.lowest <= v && v <= w.highest)
    }

    /// Whether machine `n` said, since its link last opened, that it runs
    /// fold version `pair`.
    #[must_use]
    pub fn folds(&self, n: u32, pair: (u64, u64)) -> bool {
        self.words.get(ix(n)).is_some_and(|w| w.said && w.folds.contains(&pair))
    }

    /// The room its lists hold, in bytes.
    #[cfg(feature = "tally")]
    #[must_use]
    pub fn room(&self) -> u64 {
        use crate::tally::cap;
        cap(&self.rows)
            + self.rows.iter().map(cap).sum::<u64>()
            + cap(&self.listed)
            + cap(&self.words)
            + self.words.iter().map(|w| cap(&w.folds)).sum::<u64>()
    }
}

/// What a step reads: the group's state and the facts Node holds.
#[derive(Clone, Copy, Debug)]
pub struct Facts<'a> {
    /// The time, in milliseconds of the steady clock.
    pub now: u64,
    /// The group's voters, rising by peer id, as its last applied config
    /// entry left them.
    pub voters: &'a [u64],
    /// Its learners, rising by peer id, as that entry left them.
    pub learners: &'a [u64],
    /// The own-log index of that config entry.
    pub config_at: u64,
    /// The group's applied index.
    pub applied: u64,
    /// Its commit index.
    pub commit: u64,
    /// The table of machines; row 0 is this server.
    pub machines: &'a Machines,
    /// The code hashes each machine said it can run.
    pub codes: &'a Codes,
    /// The resource's home table.
    pub home: &'a Home,
    /// The group's own records: its stored placement and its incarnation.
    pub own: &'a Own,
}

/// The one change a step gives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Out {
    /// A placement entry for the group's own log (SHAPES 8, code 132):
    /// [`Fx::placement`], in its order.
    Place,
    /// A config entry that adds this peer as a learner.
    Learner(u64),
    /// A config entry that makes this learner a voter.
    Promote(u64),
    /// A config entry that makes this voter a learner again (`growth.3`).
    Demote(u64),
    /// A config entry that removes this peer.
    Remove(u64),
    /// A first placement of the group's record for the home group (SHAPES
    /// 8, kind 2): [`Fx::placement`].
    First,
    /// An update of the group's record for the home group (kind 3), its
    /// `at` this own-log index.
    Update {
        /// The own-log index the update reflects.
        at: u64,
    },
    /// A dial of this machine, by its server number (`Machines::reach`).
    Dial(u32),
    /// A transfer of the group's leadership to this voter (HEAL 2.6):
    /// Raft's `transfer_leader`, each `TIMEOUT-NOW` it sends carrying the
    /// hand-back bit when `hand_back` is set (`handback.3`).
    Transfer {
        /// The voter that is to lead.
        to: u64,
        /// Whether it answers the preferred member's ask, not a lead hint.
        hand_back: bool,
    },
    /// A lead hint's record for the home group (SHAPES 8, kind 4), naming
    /// this machine the group's preferred member (`planner-hints.3`).
    Hint(u64),
}

impl Out {
    /// Whether it goes into the group's own log, so it is in flight until
    /// applied.
    fn logged(self) -> bool {
        !matches!(self, Out::First | Out::Update { .. } | Out::Dial(_) | Out::Transfer { .. } | Out::Hint(_))
    }
}

/// A step's room: the placement a [`Out::Place`] or an [`Out::First`]
/// names.
#[derive(Clone, Debug, Default)]
pub struct Fx {
    /// The placement, in its order.
    pub placement: Vec<u64>,
}

impl Fx {
    /// A room that holds nothing.
    #[must_use]
    pub fn new() -> Fx {
        Fx::default()
    }

    /// Empties it, keeping its room.
    pub fn clear(&mut self) {
        self.placement.clear();
    }

    /// The room it holds, in bytes.
    #[cfg(feature = "tally")]
    #[must_use]
    pub fn room(&self) -> u64 {
        crate::tally::cap(&self.placement)
    }
}

/// The resource's machines as `growth.2` and `.3` count them (HEAL 2.5,
/// "Counting machines").
#[derive(Clone, Copy, Debug, Default)]
struct Count {
    /// The machines counted.
    all: u64,
    /// Those of them that are live: not gone, nor gone by a hint.
    live: u64,
    /// Whether one is counted only by a listing within `evict.after`,
    /// which time alone ends.
    timed: bool,
}

/// A follower's last answer.
#[derive(Clone, Copy, Debug)]
struct Seat {
    peer: u64,
    /// The highest index it said it holds.
    matched: u64,
    /// When its last answer came.
    answered: u64,
    /// Whether its last answer said its main thread is stalled
    /// (`watchdog.3`).
    stalled: bool,
}

/// One group's growth and healing, while this copy leads it.
#[derive(Clone, Debug)]
pub struct Heal {
    opts: Opts,
    /// The index of the change in flight: in flight until the group has
    /// applied it.
    busy: Option<u64>,
    /// Each follower's last answer, the config's members' kept at each
    /// config entry.
    seats: Vec<Seat>,
    /// The config entry the seats were kept at.
    config_at: u64,
    /// A place hint not yet stored; empty for none.
    place: Vec<u64>,
    /// The gone hints, oldest first.
    hinted: Vec<u64>,
    /// The last update asked of the home group: its `at` and when.
    asked: Option<(u64, u64)>,
    /// The last first placement asked: its length and when.
    first: Option<(u64, u64)>,
    /// When the last dial was asked.
    dialled: Option<u64>,
    /// A hand-back ask kept: its asker and when it came.
    ask: Option<(u64, u64)>,
    /// A lead hint kept: the machine it names; 0 for none.
    hint: u64,
    /// When the lead hint's record was last asked.
    hint_at: Option<u64>,
    /// Whether the home table named the lead hint's machine at a step
    /// since the hint came: its record is then never sent again.
    named: bool,
    /// When the last transfer was given.
    moved: Option<u64>,
    /// Whether the last step left it at rest.
    rest: bool,
    /// Whether this server's main thread is stalled, as its thread was
    /// told (HEAL 2.8): a step that leads hands the group away.
    away: bool,
    /// Whether a transfer was given while `away`, since it was last told.
    handed: bool,
    /// Whether this server's thread is short or low, as Node told it (HEAL
    /// 2.11): a step that leads hands the group away.
    short: bool,
    /// This server's stop, as its thread was told (HEAL 2.7).
    stop: Option<stop::Kind>,
    /// Whether calls at the group still run at this copy.
    calls: bool,
    /// A leaver's ask kept.
    leave: Option<Leave>,
    /// The yes the last step gave, until Node takes it.
    yes: Option<(u64, u64)>,
}

/// A leaver's `LEAVE` ask, kept by its group's leader (HEAL 2.7).
#[derive(Clone, Copy, Debug)]
struct Leave {
    peer: u64,
    /// When `leave.ms` from its first ask ends.
    due: u64,
    /// Whether this ask has its yes.
    answered: bool,
    /// Whether another leaver's ask takes its place: its leaver is none of
    /// the voters and its yes waits.
    yields: bool,
}

impl Heal {
    /// A group's heal, before its first gain.
    #[must_use]
    pub fn new(opts: Opts) -> Heal {
        Heal {
            opts,
            busy: None,
            seats: Vec::new(),
            config_at: 0,
            place: Vec::new(),
            hinted: Vec::new(),
            asked: None,
            first: None,
            dialled: None,
            ask: None,
            hint: 0,
            hint_at: None,
            named: false,
            moved: None,
            rest: false,
            away: false,
            handed: false,
            short: false,
            stop: None,
            calls: false,
            leave: None,
            yes: None,
        }
    }

    /// This copy gained the group's leadership, its log ending at `last`:
    /// every entry up to it counts as in flight, as Raft's pending config
    /// index does, and what the last term asked or heard is forgotten.
    pub fn lead(&mut self, last: u64) {
        self.busy = Some(last);
        self.seats.clear();
        self.place.clear();
        self.hinted.clear();
        self.asked = None;
        self.first = None;
        self.dialled = None;
        self.ask = None;
        self.hint = 0;
        self.hint_at = None;
        self.named = false;
        self.moved = None;
        self.rest = false;
        self.leave = None;
        self.yes = None;
    }

    /// A follower's accepted answer (an `APPENDED` that took the append):
    /// `peer` holds the log up to `matched`, the index of an append it
    /// accepted and holds on its disk, at `now`; `stalled`, its flag bit
    /// 5, says its main thread is stalled (`watchdog.3`). A refused one
    /// goes to [`Heal::refused`]. Once an answer, on the hot path: no heap
    /// call once its seat is made.
    #[inline]
    pub fn answer(&mut self, peer: u64, matched: u64, stalled: bool, now: u64) {
        if let Some(s) = self.seats.iter_mut().find(|s| s.peer == peer) {
            s.matched = s.matched.max(matched);
            if now >= s.answered {
                s.answered = now;
                s.stalled = stalled;
            }
            return;
        }
        self.seats.push(Seat { peer, matched, answered: now, stalled });
    }

    /// A follower's refused answer (an `APPENDED` that refused the
    /// append), at `now`: it answers now, but its hint names its own log's
    /// end, which may hold another term's entries, so it raises nothing it
    /// holds (`learners.3`). Its stalled flag is kept as an accepted
    /// answer's is. Once an answer, on the hot path: no heap call once its
    /// seat is made.
    #[inline]
    pub fn refused(&mut self, peer: u64, stalled: bool, now: u64) {
        if let Some(s) = self.seats.iter_mut().find(|s| s.peer == peer) {
            if now >= s.answered {
                s.answered = now;
                s.stalled = stalled;
            }
            return;
        }
        self.seats.push(Seat { peer, matched: 0, answered: now, stalled });
    }

    /// A `TRANSFER` from `peer` at `now`, at this leader's term: the
    /// preferred member asks for the leadership (`handback.1`). Kept until
    /// a step takes it or drops it, and at most half of `won`.
    pub fn asked(&mut self, peer: u64, now: u64) {
        self.ask = Some((peer, now));
        self.rest = false;
    }

    /// A planner's lead hint for this group, naming machine `peer`
    /// (`planner-hints.3`, `.4`): kept until it is done or dropped (HEAL
    /// 2.6, "When a lead hint is dropped") or a later hint replaces it. A
    /// hint that names another machine than the one kept starts afresh. A
    /// hint that names peer 0, no machine, is refused and changes nothing.
    pub fn lead_hint(&mut self, peer: u64) {
        if peer == 0 {
            return;
        }
        if self.hint != peer {
            self.hint_at = None;
            self.named = false;
        }
        self.hint = peer;
        self.rest = false;
    }

    /// The change the last step gave went into the log at `index`.
    pub fn proposed(&mut self, index: u64) {
        self.busy = Some(index);
    }

    /// Raft dropped the change the last step gave.
    pub fn dropped(&mut self) {
        self.busy = None;
        self.rest = false;
    }

    /// A planner's gone hint for machine `peer` (`planner-hints.1`, `.2`).
    pub fn gone_hint(&mut self, peer: u64) {
        if !self.hinted.contains(&peer) {
            if len64(&self.hinted) >= HINTS {
                self.hinted.remove(0);
            }
            self.hinted.push(peer);
        }
        self.rest = false;
    }

    /// A planner's place hint: the placement `peers`, in its order
    /// (`planner-hints.5`). A placement names one machine or more, each
    /// once (SHAPES 8), so a hint that does not is dropped.
    pub fn place_hint(&mut self, peers: &[u64]) {
        self.place.clear();
        let twice = peers.iter().any(|p| peers.iter().filter(|q| *q == p).nth(1).is_some());
        if !peers.is_empty() && !twice {
            self.place.extend_from_slice(peers);
        }
        self.rest = false;
    }

    /// The watchdog's verdict on this server's main thread, as its thread
    /// was told it (`watch::Told::hands_away`; HEAL 2.8): while `yes`, a
    /// step that leads hands the group away. Kept across a gain; a heal
    /// starts healthy.
    pub fn stalled(&mut self, yes: bool) {
        self.away = yes;
        self.handed = false;
        self.rest = false;
    }

    /// Whether this server's thread is short or low (HEAL 2.11), as Node
    /// tells it at each change of the level and each heal it makes before
    /// its first step: while `yes`, a step that leads hands the group away
    /// by the watchdog's hand-away, which `handed` does not count. Kept
    /// across a gain; a heal starts with room.
    pub fn short(&mut self, yes: bool) {
        self.short = full::short_hands_away(yes);
        self.rest = false;
    }

    /// Whether a step gave a transfer for the watchdog since the verdict
    /// last changed (health: the groups handed away).
    #[must_use]
    pub fn handed(&self) -> bool {
        self.handed
    }

    /// This server stops (HEAL 2.7): `Some` with the stop's kind, from
    /// the front's form 22; a step that leads hands the group away once
    /// its calls have ended (`clean-stop.7`). Kept across a gain.
    pub fn stopping(&mut self, kind: Option<stop::Kind>) {
        self.stop = kind;
        self.rest = false;
    }

    /// Whether calls at the group still run at this copy (HEAL 2.7: a
    /// stopping leader hands a group away only once they have ended).
    pub fn calls(&mut self, running: bool) {
        self.calls = running;
        self.rest = false;
    }

    /// A leaver's `LEAVE` ask from `peer` came at `now` (HEAL 2.7), under
    /// this server's `dials`, one copy a thread: an ask kept takes its due
    /// time from its first ask, so no heal holds a copy of `leave.ms`. One
    /// ask is kept at a time: another leaver's, while one waits
    /// unanswered, is passed over, and its leaver asks again; but not
    /// while the one kept is a non-voter's whose yes waits, since only a
    /// voter's kept ask can bring a dead voter's removal.
    pub fn leave(&mut self, peer: u64, now: u64, dials: &stop::Dials) {
        match &mut self.leave {
            Some(l) if l.peer == peer => l.answered = false,
            Some(l) if !l.answered && !l.yields => {}
            _ => {
                let due = now.saturating_add(dials.leave_ms);
                self.leave = Some(Leave { peer, due, answered: false, yields: false });
            }
        }
        self.rest = false;
    }

    /// The yes a step gave a leaver, taken once: the leaver and the index
    /// it names, which Node sends as `LEAVE` kind 2.
    pub fn yes(&mut self) -> Option<(u64, u64)> {
        self.yes.take()
    }

    /// The leaver whose ask this leader keeps, if any (health).
    #[must_use]
    pub fn leaver(&self) -> Option<u64> {
        self.leave.map(|l| l.peer)
    }

    /// The step, every item read (HEAL 2.5, "The order of a step"): at
    /// most one change, its placement in `fx`.
    pub fn step(&mut self, f: &Facts<'_>, fx: &mut Fx) -> Option<Out> {
        fx.clear();
        self.rest = false;
        if self.config_at != f.config_at {
            self.config_at = f.config_at;
            self.seats.retain(|s| member(f, s.peer));
        }
        if !self.hinted.is_empty() {
            // `planner-hints.1`: a gone hint for a machine this server's
            // own link reaches is stale, dropped so that it never counts
            // once the link goes down. Off, it is kept.
            rule!("planner-hints.1", {
                self.hinted
                    .retain(|&p| f.machines.server(p).and_then(|n| f.machines.get(n)).is_none_or(|m| m.link.is_none()));
            });
        }
        if self.busy.is_some_and(|b| f.applied >= b) {
            self.busy = None;
        }
        if self.hint != 0 {
            self.hint_stands(f);
        }
        let mut wait = self.busy.is_some();
        if !wait {
            // HEAL 2.7: a leaving only voter promotes a learner before
            // anything else, so that it can hand the group over.
            if let Some(out) = self.promote_first(f) {
                self.busy = Some(PENDING);
                return Some(out);
            }
            if let Some(out) = self.change(f, fx, &mut wait) {
                if out.logged() {
                    self.busy = Some(PENDING);
                }
                if let Out::Dial(_) = out {
                    self.dialled = Some(f.now);
                }
                return Some(out);
            }
            if self.leave.is_some() {
                if let Some(out) = self.leave_step(f, &mut wait) {
                    self.busy = Some(PENDING);
                    return Some(out);
                }
            }
            if self.ask.is_some() || self.hint != 0 || self.away || self.short || self.stop.is_some() {
                if let Some(out) = self.transfer(f, &mut wait) {
                    return Some(out);
                }
            }
        }
        if let Some(out) = self.record(f, &mut wait) {
            return Some(out);
        }
        if self.hint != 0 {
            if let Some(out) = self.hint_record(f, &mut wait) {
                return Some(out);
            }
        }
        // An ask or a hint kept is waited on, and so is a group a stalled
        // server still leads: time or an answer moves it. A short one waits
        // in its hand-away, so stopping too it rests as a stop does (2.11).
        if self.ask.is_some() || self.hint != 0 || self.away {
            wait = true;
        }
        self.rest = !wait;
        None
    }

    /// The step at a tick: nothing at once while at rest, else
    /// [`Heal::step`].
    #[inline]
    pub fn tick(&mut self, f: &Facts<'_>, fx: &mut Fx) -> Option<Out> {
        if self.rest {
            return None;
        }
        self.step(f, fx)
    }

    /// Whether the last step left it at rest: it gave nothing and waits on
    /// nothing that time or an answer alone can move. Node asks it at a
    /// tick before it builds the step's facts, one field read.
    #[inline]
    #[must_use]
    pub fn at_rest(&self) -> bool {
        self.rest
    }

    /// The room its lists hold, in bytes.
    #[cfg(feature = "tally")]
    #[must_use]
    pub fn room(&self) -> u64 {
        use crate::tally::cap;
        cap(&self.seats) + cap(&self.place) + cap(&self.hinted)
    }

    /// Items 1 to 7 of a step: a change for the group's log, an ask of
    /// the home group, or a dial. `wait` is set when a change waits on
    /// time or an answer.
    #[allow(clippy::too_many_lines)]
    fn change(&mut self, f: &Facts<'_>, fx: &mut Fx, wait: &mut bool) -> Option<Out> {
        let me = f.machines.get(0).map_or(0, |m| m.peer);
        let p = f.own.placement();
        let (v, l) = (f.voters, f.learners);
        let allowed = f.home.settings().map_or(&[][..], |s| s.hashes.as_slice());
        // 1. A place hint is written as it is, and dropped once stored.
        if !self.place.is_empty() {
            if self.place.as_slice() == p {
                self.place.clear();
            } else if rule!("planner-hints.5", true, off = false) {
                // `planner-hints.5`: a place hint becomes the stored
                // placement. Off, it is passed over.
                fx.placement.extend_from_slice(&self.place);
                return Some(Out::Place);
            }
        }
        // 2. The record's longer placement goes into the log (HEAL 2.2).
        let rec = f.home.record(f.own.group());
        if let Some(r) = rec {
            if len64(r.placement) > len64(p) {
                fx.placement.extend_from_slice(r.placement);
                return Some(Out::Place);
            }
        }
        // 3. A placed machine gone or retiring, or outside the config and
        // unable to run an allowed hash, gives its place to a pick.
        if let Some(k) = (0u32..).zip(p).find(|&(_, &x)| x != me && self.leaving(f, x, allowed)).map(|(k, _)| k) {
            if let Some(q) = self.pick(f, p, allowed) {
                // `healing-self.15`: the new placement goes into the log
                // before any add. Off, the pick is added at once.
                return Some(rule!(
                    "healing-self.15",
                    {
                        fx.placement.extend_from_slice(p);
                        fx.placement[ix(k)] = q;
                        Out::Place
                    },
                    off = Out::Learner(q)
                ));
            }
            if let Some(n) = self.dial(f, p, allowed, wait) {
                return Some(Out::Dial(n));
            }
        }
        // 4. Growth's placement: fewer than three placed grows to three,
        // keeping its order, then the voters it leaves out, then picks;
        // with no record yet, it waits for one. `growth.1`: off, a
        // placement never grows.
        if len64(p) < 3 && rec.is_some() && rule!("growth.1", true, off = false) {
            fx.placement.extend_from_slice(p);
            for &x in v {
                // `meta-members.2`: a retiring voter comes after the picks,
                // only while none stands in for it. Off, before them.
                if !fx.placement.contains(&x) && !rule!("meta-members.2", self.retiring(f, x), off = false) {
                    fx.placement.push(x);
                }
            }
            while len64(&fx.placement) < 3 {
                match self.pick(f, &fx.placement, allowed) {
                    Some(q) => fx.placement.push(q),
                    None => break,
                }
            }
            for &x in v {
                if len64(&fx.placement) < 3 && !fx.placement.contains(&x) {
                    fx.placement.push(x);
                }
            }
            let len = len64(&fx.placement);
            if len > len64(p) {
                match rec {
                    None => {}
                    Some(r) if !r.placed => {
                        if len > len64(r.placement) {
                            let again = self.opts.again_ms;
                            if self.first.is_some_and(|(n, at)| n == len && f.now < at.saturating_add(again)) {
                                *wait = true;
                            } else {
                                self.first = Some((len, f.now));
                                return Some(Out::First);
                            }
                        }
                    }
                    Some(_) => return Some(Out::Place),
                }
                fx.placement.clear();
            } else {
                fx.placement.clear();
                if let Some(n) = self.dial(f, p, allowed, wait) {
                    return Some(Out::Dial(n));
                }
            }
        }
        // 5. At four voters, a gone voter goes; else a voter the placement
        // leaves out, once the others answer now and hold the commit.
        // `healing-self.8`: a gone voter is removed only from four. Off,
        // from any count.
        if rule!("healing-self.8", len64(v) == 4, off = true) {
            // `healing-self.6`: only a voter is removed. Off, a learner
            // too, in peer order with them.
            let seats = if rule!("healing-self.6", true, off = false) { &[][..] } else { l };
            // `healing-self.7`: only a voter gone to the leader. Off, any.
            let out = v
                .iter()
                .chain(seats)
                .copied()
                .filter(|&x| x != me && rule!("healing-self.7", self.gone(f, x), off = true))
                .min();
            if let Some(x) = out {
                return Some(Out::Remove(x));
            }
        }
        // `healing-self.10`: a surplus removal only from four. Off, from
        // any count.
        if rule!("healing-self.10", len64(v) == 4, off = true) {
            for &x in v {
                // `healing-self.11`: the voter the placement leaves out.
                // Off, any voter but the leader.
                if x == me || !rule!("healing-self.11", !p.contains(&x), off = true) {
                    continue;
                }
                let others = v.iter().all(|&y| y == x || y == me || self.holds(f, y));
                // `healing-self.12`: once the voters left answer now and
                // hold the commit index. Off, at once.
                if rule!("healing-self.12", others, off = true) {
                    return Some(Out::Remove(x));
                }
                *wait = true;
            }
        }
        // 6. A gone learner goes; then one the placement leaves out.
        // `growth.4`: off, a gone learner stays.
        if let Some(&x) = l.iter().find(|&&x| self.gone(f, x)) {
            if rule!("growth.4", true, off = false) {
                return Some(Out::Remove(x));
            }
        }
        if let Some(&x) = l.iter().find(|&&x| !p.contains(&x)) {
            // `healing-self.20`: no resource keeps a standby, of one group
            // or more (HEAL 2.5 item 6). Off, it keeps one.
            if rule!("healing-self.20", true, off = false) {
                return Some(Out::Remove(x));
            }
        }
        // 7. The step back, a promotion, an add. A count that holds a
        // machine only by its listing waits: time alone moves it.
        let c = if len64(v) <= 2 { self.count(f, allowed) } else { Count::default() };
        let count = c.all;
        if c.timed && c.live < 3 {
            *wait = true;
        }
        if let [a, b] = *v {
            let other = if a == me { b } else { a };
            if c.live < 3
                && count > 2
                && !self.retiring(f, a)
                && !self.retiring(f, b)
                && (a == me || b == me)
                && self.answers(f, other)
            {
                // `growth.3`: two voters with fewer than three live
                // machines step back to one, the voter that is not the
                // leader made a learner, only while it answers now (HEAL
                // 2.4's pick). Off, they stay at two.
                if rule!("growth.3", true, off = false) {
                    return Some(Out::Demote(other));
                }
            }
        }
        // `healing-self.4`: a promotion from three voters to four, never
        // from four. Off, from any count.
        if rule!("healing-self.4", len64(v) <= 3, off = true) {
            let mut first = None;
            // A placed machine outside the config and not gone, or a
            // retiring learner, holds back a promotion from one voter; a
            // gone one is passed over; a learner not ready waits.
            let (mut held, mut passed, mut unready) = (false, false, false);
            for &x in p {
                // `healing-self.3`: only a learner is promoted. Off, a
                // voter too.
                if v.contains(&x) && rule!("healing-self.3", true, off = false) {
                    continue;
                }
                if !v.contains(&x) && !l.contains(&x) {
                    if self.gone(f, x) {
                        passed = true;
                    } else {
                        held = true;
                    }
                    continue;
                }
                // `meta-members.2`: never a machine that said it is
                // retiring. Off, one is.
                if rule!("meta-members.2", self.retiring(f, x), off = false) {
                    held = true;
                    continue;
                }
                if x != me && !self.ready(f, x) {
                    unready = true;
                    continue;
                }
                first = first.or(Some(x));
            }
            // `growth.2`: from one voter, only once every placed machine
            // but the voter that is not gone is a learner ready to promote,
            // two back to back while none placed is gone, and only alone
            // while the resource has two machines. Off, one at once.
            let (shaped, together) = if len64(v) < 2 && rule!("growth.2", true, off = false) {
                (!held && ((len64(p) >= 3 && !passed) || count <= 2), true)
            } else {
                (true, false)
            };
            // A promotion waits on an answer only when the answers alone
            // would let it go.
            if shaped {
                if let Some(x) = first.filter(|_| !(together && unready)) {
                    return Some(Out::Promote(x));
                }
                if unready {
                    *wait = true;
                }
            }
        }
        for &x in p {
            // `healing-self.1`: only a machine outside the config is
            // added. Off, any placed machine.
            if !rule!("healing-self.1", !v.contains(&x) && !l.contains(&x), off = true) {
                continue;
            }
            let Some((n, m)) = row(f, x) else { continue };
            if self.gone_row(n, m) || full::says(m) {
                continue;
            }
            // `meta-members.2` and `meta-catalog.3`: never a machine that
            // is retiring, nor one that cannot run an allowed hash.
            if rule!("meta-members.2", retiring(n, m), off = false) {
                continue;
            }
            if !rule!("meta-catalog.3", n == 0 || f.codes.runs(n, allowed), off = true) {
                continue;
            }
            // `cluster-version.3` (`version::joins`): never a machine that
            // has not said it speaks the group's version.
            if !version::joins(f.codes, n, f.home, f.own) {
                continue;
            }
            // `healing-self.16`: only a machine the leader's own link
            // reached within `evict.after`. Off, any.
            if rule!("healing-self.16", self.reached(f, n, m), off = true) {
                // `healing-self.2`: the add makes a learner. Off, a voter.
                return Some(rule!("healing-self.2", Out::Learner(x), off = Out::Promote(x)));
            }
            // `healing-self.17`: one not reached is dialled first. Off,
            // never.
            if m.link.is_none() && !m.address.is_empty() && rule!("healing-self.17", true, off = false) {
                if self.dial_waits(f) {
                    *wait = true;
                    continue;
                }
                return Some(Out::Dial(n));
            }
        }
        None
    }

    /// Item 8: the group's record differs from its committed config or its
    /// stored placement, so an update goes to the home group, once its
    /// index is above the record's `at`.
    fn record(&mut self, f: &Facts<'_>, wait: &mut bool) -> Option<Out> {
        let r = f.home.record(f.own.group())?;
        let p = f.own.placement();
        let raise = f.own.incarnation() > r.incarnation;
        let differs = !same(r.voters, f.voters)
            || !same(r.learners, f.learners)
            || (!same(r.placement, p) && len64(p) >= len64(r.placement))
            || raise;
        if !differs {
            self.asked = None;
            return None;
        }
        let at = f.config_at.max(f.own.placed());
        // `meta-directory.1`: a record that differs from the config is
        // written again. Off, it is left.
        if !(raise || at > r.at) || !rule!("meta-directory.1", true, off = false) {
            return None;
        }
        let again = self.opts.again_ms;
        if self.asked.is_some_and(|(a, t)| a == at && f.now < t.saturating_add(again)) {
            *wait = true;
            return None;
        }
        self.asked = Some((at, f.now));
        Some(Out::Update { at })
    }

    /// Where the lead hint stands (HEAL 2.6, "A lead hint" and "When a
    /// lead hint is dropped"). One naming this server is done once the
    /// table names it. One whose machine the table named at a step is
    /// dropped once the table names another: the home group picked again
    /// (`handback.5`) or took a later record, and the record sent again
    /// would undo that. One whose machine is in neither the config nor the
    /// stored placement, or is gone, can never take its transfer, and is
    /// dropped so the step can rest.
    fn hint_stands(&mut self, f: &Facts<'_>) {
        let h = self.hint;
        if f.home.preferred(f.own.group()) == h {
            self.named = true;
            if f.machines.get(0).is_some_and(|m| m.peer == h) {
                self.hint = 0;
                return;
            }
        } else if self.named {
            self.hint = 0;
            return;
        }
        if (!member(f, h) && !f.own.placement().contains(&h)) || self.gone(f, h) {
            self.hint = 0;
        }
    }

    /// After item 7 (HEAL 2.6): a lead hint's transfer, once the home
    /// table names its machine, else a hand-back's; none while a transfer
    /// given within `won` may still run. An ask that cannot be taken is
    /// dropped; one kept half of `won` is dropped too, since its asker
    /// gives its place up `won` after its grant, before it sent the ask.
    /// While this server's main thread is stalled (HEAL 2.8) or its thread
    /// is short (2.11), a hint or an ask that cannot go yet does not hold
    /// the group: it is handed away, once a kept hint's record has gone, if
    /// it can go.
    fn transfer(&mut self, f: &Facts<'_>, wait: &mut bool) -> Option<Out> {
        let won = self.opts.won_ms;
        if self.ask.is_some_and(|(_, at)| f.now >= at.saturating_add(won / 2)) {
            self.ask = None;
        }
        if self.moved.is_some_and(|t| f.now < t.saturating_add(won)) {
            *wait = true;
            return None;
        }
        let preferred = f.home.preferred(f.own.group());
        let out = match self.asked_for(f, preferred, wait) {
            Some(out) => Some(out),
            // A kept hint whose record has never gone holds a stopping
            // leader's hand-over and the hand-away until it goes, after
            // item 8's update: once the home table names the machine, its
            // own hand-back brings the group to it from whoever leads, so
            // the hint outlives this leadership.
            None if (self.stop.is_some() || self.away || self.short) && self.hint_first(f) => None,
            // A stopping leader's hand-over (HEAL 2.7), the watchdog's pick,
            // once the group's calls at it have ended, short or not.
            None if self.stop.is_some() => self.hand_over(f, preferred, wait),
            None if self.away || self.short => self.hand_away(f, preferred, wait),
            None => None,
        };
        if out.is_some() && self.away {
            self.handed = true;
        }
        out
    }

    /// The watchdog's hand-away (HEAL 2.8, `watchdog.1`): to the preferred
    /// member if it is a voter and a target, else to the target voter with
    /// the highest match, the lower peer id first among equals; with none,
    /// the leader leads on and waits for an answer or time. The walk reads
    /// each seat's own fields first, and the config and the machine's row
    /// only for a seat that answered healthy, now, at the commit: it is
    /// [`Heal::target`] for each seat, the seats one a peer, with no
    /// search of the seats again.
    fn hand_away(&mut self, f: &Facts<'_>, preferred: u64, wait: &mut bool) -> Option<Out> {
        let Some(to) = self.away_target(f, preferred) else {
            *wait = true;
            return None;
        };
        self.moved = Some(f.now);
        Some(Out::Transfer { to, hand_back: false })
    }

    /// The hand-away's target: the preferred member if it is a voter and a
    /// target, else the target voter with the highest match, the lower
    /// peer id first among equals.
    fn away_target(&self, f: &Facts<'_>, preferred: u64) -> Option<u64> {
        if voter(f, preferred) && self.target(f, preferred) {
            Some(preferred)
        } else {
            let mut best: Option<(u64, u64)> = None;
            for s in &self.seats {
                let better = best.is_none_or(|(m, p)| s.matched > m || (s.matched == m && s.peer < p));
                if better && self.holds_now(f, s) && !said_stalled(s) && voter(f, s.peer) && !self.barred_row(f, s.peer)
                {
                    best = Some((s.matched, s.peer));
                }
            }
            best.map(|(_, p)| p)
        }
    }

    /// A stopping leader's hand-over (HEAL 2.7, `clean-stop.7`): once the
    /// group's calls at this copy have ended, to the hand-away's target.
    /// With none, it waits only while another voter could become one: one
    /// that is not gone and says neither draining, retiring nor full; else
    /// it hands nothing over and does not wait.
    fn hand_over(&mut self, f: &Facts<'_>, preferred: u64, wait: &mut bool) -> Option<Out> {
        if !sites::hands_over(self.stop, self.calls) {
            *wait = true;
            return None;
        }
        if let Some(to) = self.away_target(f, preferred) {
            self.moved = Some(f.now);
            return Some(Out::Transfer { to, hand_back: false });
        }
        if f.voters.iter().any(|&v| !self.barred_row(f, v) && !self.gone(f, v)) {
            *wait = true;
        }
        None
    }

    /// `clean-stop.4`: a leaving only voter promotes a caught-up learner
    /// that answers now and is not retiring, before any other change.
    fn promote_first(&self, f: &Facts<'_>) -> Option<Out> {
        if !sites::promotes_first(self.stop, len64(f.voters)) {
            return None;
        }
        f.learners.iter().copied().find(|&x| !self.retiring(f, x) && self.ready(f, x)).map(Out::Promote)
    }

    /// The leader's side of a leave (HEAL 2.7), after items 1 to 7: the
    /// kept ask dropped once its leaver is not heard saying retiring, a
    /// retiring leaver removed from two voters, a dead voter removed for a
    /// leave that waits past `leave.ms`, or the yes, kept for Node.
    fn leave_step(&mut self, f: &Facts<'_>, wait: &mut bool) -> Option<Out> {
        let ask = self.leave?;
        let me = f.machines.get(0).map_or(0, |m| m.peer);
        let (lv, v) = (ask.peer, f.voters);
        // The clean-stop model's `Ret(l, Lv)` on `RemoveDead`: a leaver
        // not heard saying retiring, as a new life that came back says
        // nothing, has no leave running here, so its ask is dropped and
        // nothing is removed or given for it. It asks again, if it still
        // leaves, once its pings say so. This server's own row never says
        // it here, so an ask of its own is dropped too.
        if !self.retiring(f, lv) {
            self.leave = None;
            return None;
        }
        let n = len64(v);
        let leaver_votes = voter(f, lv);
        if leaver_votes && sites::removes_from_two(n) {
            return Some(Out::Remove(lv));
        }
        if ask.answered {
            return None;
        }
        // A non-voter's ask whose yes waits gives way to the next ask: it
        // never needs a dead voter removed, and a voter's may.
        if let Some(l) = &mut self.leave {
            l.yields = !leaver_votes;
        }
        // The voters but the leaver that answer now, this server counted;
        // of those, the ones that do not say retiring, since a voter that
        // leaves too is no voter left for the yes; and, for `clean-stop.2`
        // below, whether each that answers, but this server, holds the
        // commit index, and the least index they hold.
        let (mut answering, mut staying) = (0u64, 0u64);
        let (mut all, mut least) = (true, u64::MAX);
        for &x in v.iter().filter(|&&x| x != lv) {
            if x == me {
                answering += 1;
                staying += 1;
            } else if self.answers(f, x) {
                answering += 1;
                if !self.retiring(f, x) {
                    staying += 1;
                }
                match self.seats.iter().find(|s| s.peer == x) {
                    Some(s) if s.matched >= f.commit => least = least.min(s.matched),
                    _ => all = false,
                }
            }
        }
        if answering * 2 <= n {
            // `clean-stop.5`, the clean-stop model's `deadask`: only while
            // the ask waits unanswered, from `leave.ms` after it first came,
            // and while the leaver answers, so that it and this server are
            // a majority of the voters left.
            let due = f.now >= ask.due;
            if leaver_votes && self.answers(f, lv) && sites::removes_dead(due) {
                if let Some(&d) = v.iter().find(|&&x| x != lv && x != me && !self.answers(f, x)) {
                    return Some(Out::Remove(d));
                }
            }
            *wait = true;
            return None;
        }
        if staying * 2 <= n {
            *wait = true;
            return None;
        }
        if leaver_votes {
            let allowed = f.home.settings().map_or(&[][..], |s| s.hashes.as_slice());
            if self.can_replace(f, lv, allowed) {
                *wait = true;
                return None;
            }
            if !sites::stays() {
                return Some(Out::Remove(lv));
            }
        }
        // `clean-stop.2`: every voter left that answers now, a majority
        // (above), holds the commit index; the yes names the least index
        // they hold. Read over every voter left, one of the new config
        // that died behind would hold the leave for good (HEAL 2.7, "One
        // reading").
        if !sites::holds(all) {
            *wait = true;
            return None;
        }
        let index = if least == u64::MAX { f.commit } else { least };
        self.yes = Some((lv, index));
        if let Some(l) = &mut self.leave {
            l.answered = true;
        }
        None
    }

    /// Whether a spare can take leaver `lv`'s place (`clean-stop.1`): a
    /// placed machine outside the voters that is not leaving and can be
    /// reached, answering now as a learner or its link up (the clean-stop
    /// model's `Heals` reads `Ans(l, s)`), or a pick.
    fn can_replace(&self, f: &Facts<'_>, lv: u64, allowed: &[u8]) -> bool {
        let p = f.own.placement();
        p.iter().any(|&x| {
            x != lv
                && !voter(f, x)
                && row(f, x).is_some_and(|(_, m)| m.link.is_some() || self.answers(f, x))
                && !self.leaving(f, x, allowed)
        }) || self.pick(f, p, allowed).is_some()
    }

    /// A lead hint's transfer, once the home table names its machine, else
    /// a hand-back's (HEAL 2.6).
    fn asked_for(&mut self, f: &Facts<'_>, preferred: u64, wait: &mut bool) -> Option<Out> {
        if self.hint != 0 {
            let h = self.hint;
            // `planner-hints.3`: the transfer waits until the home table
            // names the machine, so the hand-back cannot undo it. Off, it
            // goes at once.
            let named = rule!("planner-hints.3", preferred == h, off = true);
            if named && voter(f, h) && self.target(f, h) {
                self.hint = 0;
                // `planner-hints.4`: the transfer goes at once, not after
                // the machine's own hand-back. Off, the hint is done and
                // the machine is left to ask.
                if rule!("planner-hints.4", true, off = false) {
                    self.moved = Some(f.now);
                    return Some(Out::Transfer { to: h, hand_back: false });
                }
            }
            // `planner-hints.3`: while a hint is kept, an ask from any
            // other machine is dropped. Off, it is taken as if no hint
            // were kept.
            if self.hint != 0 && rule!("planner-hints.3", true, off = false) {
                if self.ask.is_some_and(|(p, _)| p != h) {
                    self.ask = None;
                }
                return None;
            }
        }
        let (p, _) = self.ask?;
        // `handback.1`: only the ask of the member the home table names
        // preferred. Off, anyone's. `handback.2`: only a voter's. Off, a
        // learner's too.
        if !rule!("handback.1", preferred == p, off = true)
            || !rule!("handback.2", voter(f, p), off = true)
            || self.barred(f, p)
        {
            self.ask = None;
            return None;
        }
        // An asker only behind the commit, or not answering now, is
        // waited on within the ask's time, as a hint is.
        if !self.caught_up(f, p) {
            *wait = true;
            return None;
        }
        self.ask = None;
        self.moved = Some(f.now);
        // `handback.3`: its `TIMEOUT-NOW` says it is a hand-back's, so a
        // copy that holds no place drops it. Off, as a hand-over's.
        Some(Out::Transfer { to: p, hand_back: rule!("handback.3", true, off = false) })
    }

    /// Beside item 8 (HEAL 2.6): a lead hint's record for the home group,
    /// until the table first names its machine, asked again only after
    /// `again`. With no record of the group, none: it waits for one.
    fn hint_record(&mut self, f: &Facts<'_>, wait: &mut bool) -> Option<Out> {
        if !self.hint_goes(f) {
            return None;
        }
        if self.hint_at.is_some_and(|t| f.now < t.saturating_add(self.opts.again_ms)) {
            *wait = true;
            return None;
        }
        self.hint_at = Some(f.now);
        Some(Out::Hint(self.hint))
    }

    /// Whether a kept lead hint's record has never gone and is to go, so
    /// a hand-over or a hand-away waits for it.
    fn hint_first(&self, f: &Facts<'_>) -> bool {
        self.hint != 0 && self.hint_at.is_none() && self.hint_goes(f)
    }

    /// Whether a lead hint's record is still to go to the home group, its
    /// time aside: the table has not named its machine since the hint
    /// came, and holds a record of the group to name it in.
    fn hint_goes(&self, f: &Facts<'_>) -> bool {
        if self.named || f.home.incarnation(f.own.group()).is_none() {
            return false;
        }
        // `planner-hints.3`: the record goes before the transfer. Off, it
        // is never sent.
        rule!("planner-hints.3", true, off = false)
    }

    /// Whether machine `x` can take a transfer (HEAL 2.6, "A transfer's
    /// target"), but for being a voter: not barred, and it holds the
    /// commit index and answers now.
    fn target(&self, f: &Facts<'_>, x: u64) -> bool {
        !self.barred(f, x) && self.caught_up(f, x)
    }

    /// Whether machine `x` cannot take a transfer while its state stands,
    /// whatever its answers: no row, this server, says draining or
    /// retiring, its last answer said stalled, or its disk is full. A
    /// hand-back's ask from it is dropped.
    fn barred(&self, f: &Facts<'_>, x: u64) -> bool {
        self.barred_row(f, x) || self.seats.iter().any(|s| s.peer == x && said_stalled(s))
    }

    /// [`Heal::barred`] by the table of machines alone: no row, this
    /// server, says draining or retiring, or its disk is full.
    fn barred_row(&self, f: &Facts<'_>, x: u64) -> bool {
        let Some((n, m)) = row(f, x) else { return true };
        if n == 0 {
            return true;
        }
        // `planner-hints.6`: never to a machine that says draining or
        // retiring. Off, to one too.
        if rule!("planner-hints.6", m.says & (DRAINING | RETIRING) != 0, off = false) {
            return true;
        }
        full::says(m)
    }

    /// Whether follower `x`'s last answer came within two heartbeat
    /// intervals and it holds the commit index: an answer moves it.
    fn caught_up(&self, f: &Facts<'_>, x: u64) -> bool {
        self.seats.iter().any(|s| s.peer == x && self.holds_now(f, s))
    }

    /// Whether seat `s`'s last answer came within two heartbeat intervals
    /// and it holds the commit index.
    #[inline]
    fn holds_now(&self, f: &Facts<'_>, s: &Seat) -> bool {
        f.now <= s.answered.saturating_add(self.opts.answer_ms) && s.matched >= f.commit
    }

    /// The best machine to pick for a new copy, among those `placed` does
    /// not name (HEAL 2.5, "How a pick ranks machines"): the quietest.
    fn pick(&self, f: &Facts<'_>, placed: &[u64], allowed: &[u8]) -> Option<u64> {
        let mut best: Option<(Rank, u64)> = None;
        for (n, m) in f.machines.rows() {
            // `healing-self.19`: the quieter first, by the load a directory
            // listed: the fewest copies, then the most room. Off, by peer
            // id alone.
            let key = rule!("healing-self.19", rank(f, n, m), off = (0, 0, m.peer));
            // A machine that ranks no better than the best so far cannot
            // be the pick, so its filters are not read.
            if best.is_some_and(|(k, _)| key >= k) {
                continue;
            }
            if placed.contains(&m.peer) || self.gone_row(n, m) || full::says(m) {
                continue;
            }
            if !rule!("healing-self.16", self.reached(f, n, m), off = true) {
                continue;
            }
            if rule!("meta-members.2", retiring(n, m), off = false) {
                continue;
            }
            if !rule!("meta-catalog.3", n == 0 || f.codes.runs(n, allowed), off = true) {
                continue;
            }
            if !version::joins(f.codes, n, f.home, f.own) {
                continue;
            }
            best = Some((key, m.peer));
        }
        best.map(|(_, q)| q)
    }

    /// The spare to dial, among the machines `placed` does not name with
    /// an address, no link, and no reach within `evict.after`: the least
    /// lately dialled, then the quietest. None while the last dial waits
    /// its time, `wait` set.
    fn dial(&self, f: &Facts<'_>, placed: &[u64], allowed: &[u8], wait: &mut bool) -> Option<u32> {
        // `healing-self.17`: a spare is dialled first. Off, never.
        if !rule!("healing-self.17", true, off = false) {
            return None;
        }
        // While the last dial waits its time, no spare is looked for.
        if self.dial_waits(f) {
            *wait = true;
            return None;
        }
        let mut best: Option<((u64, Rank), u32)> = None;
        for (n, m) in f.machines.rows().skip(1) {
            // Ranked first, as a pick is: one no better than the best so
            // far is passed over unread.
            let key = (m.dialled.map_or(0, |t| t.saturating_add(1)), rank(f, n, m));
            if best.is_some_and(|(k, _)| key >= k) {
                continue;
            }
            if placed.contains(&m.peer) || m.link.is_some() || m.address.is_empty() || self.hinted.contains(&m.peer) {
                continue;
            }
            if retiring(n, m) || full::says(m) || !f.codes.runs(n, allowed) || self.reached(f, n, m) {
                continue;
            }
            best = Some((key, n));
        }
        best.map(|(_, n)| n)
    }

    /// Whether the last dial still waits its time.
    fn dial_waits(&self, f: &Facts<'_>) -> bool {
        self.dialled.is_some_and(|t| f.now < t.saturating_add(self.opts.again_ms))
    }

    /// How many machines the resource has, to the leader, and how many of
    /// them are live (HEAL 2.5, "Counting machines"): the config's
    /// members, and each other machine not retiring, able to run an
    /// allowed hash, and not gone nor gone by a hint or listed by a
    /// directory within `evict.after`; the live ones are those not gone.
    ///
    /// The walk stops once three live machines are counted: then neither
    /// rule can hold, whatever the rest of the table says.
    fn count(&self, f: &Facts<'_>, allowed: &[u8]) -> Count {
        let mut c = Count::default();
        for &x in f.voters.iter().chain(f.learners) {
            c.all += 1;
            c.live += u64::from(!self.gone(f, x));
        }
        for (n, m) in f.machines.rows() {
            if c.live >= 3 {
                break;
            }
            if member(f, m.peer) || retiring(n, m) || !(n == 0 || f.codes.runs(n, allowed)) {
                continue;
            }
            if !self.gone_row(n, m) {
                c.all += 1;
                c.live += 1;
            } else if self.listed_lately(f, n) {
                c.all += 1;
                c.timed = true;
            }
        }
        c
    }

    /// Whether a directory's listing named machine `n` within
    /// `evict.after`: a gone machine still counts then.
    fn listed_lately(&self, f: &Facts<'_>, n: u32) -> bool {
        f.codes.listed_at(n).is_some_and(|at| f.now <= at.saturating_add(self.opts.evict_ms))
    }

    /// Whether follower `x` answers now: its last answer within two
    /// heartbeat intervals, and its disk not full (HEAL 2.4, "Answering
    /// now").
    fn answers(&self, f: &Facts<'_>, x: u64) -> bool {
        let full = row(f, x).is_some_and(|(_, m)| full::says(m));
        !full && self.seats.iter().any(|s| s.peer == x && f.now <= s.answered.saturating_add(self.opts.answer_ms))
    }

    /// Whether follower `x` answers now and holds the commit index, for a
    /// promotion: `healing-self.14` and `learners.3`.
    fn ready(&self, f: &Facts<'_>, x: u64) -> bool {
        let Some(s) = self.seats.iter().find(|s| s.peer == x) else { return false };
        let full = row(f, x).is_some_and(|(_, m)| full::says(m));
        let now = !full && f.now <= s.answered.saturating_add(self.opts.answer_ms);
        // `healing-self.14`: only a learner that answers now. Off, one that
        // answered once.
        rule!("healing-self.14", now, off = true)
            // `learners.3`: only a learner caught up to the commit index.
            // Off, one behind.
            && rule!("learners.3", s.matched >= f.commit, off = true)
    }

    /// Whether voter `y` answers now and holds the commit index, for a
    /// surplus removal.
    fn holds(&self, f: &Facts<'_>, y: u64) -> bool {
        let full = row(f, y).is_some_and(|(_, m)| full::says(m));
        self.seats.iter().any(|s| {
            s.peer == y && !full && f.now <= s.answered.saturating_add(self.opts.answer_ms) && s.matched >= f.commit
        })
    }

    /// Whether placed machine `x` is gone to the leader, or said it is
    /// retiring, or is outside the config and cannot run an allowed hash,
    /// so no add could ever take it.
    fn leaving(&self, f: &Facts<'_>, x: u64, allowed: &[u8]) -> bool {
        row(f, x).is_some_and(|(n, m)| {
            self.gone_row(n, m)
                || retiring(n, m)
                // `meta-catalog.3`: a machine that cannot run an allowed
                // hash is replaced by healing. Off, it keeps its place.
                || rule!("meta-catalog.3", n != 0 && !f.codes.runs(n, allowed) && !member(f, x), off = false)
        })
    }

    /// Whether machine `x` said it is retiring.
    fn retiring(&self, f: &Facts<'_>, x: u64) -> bool {
        row(f, x).is_some_and(|(n, m)| retiring(n, m))
    }

    /// Whether machine `x` is gone to the leader.
    fn gone(&self, f: &Facts<'_>, x: u64) -> bool {
        row(f, x).is_some_and(|(n, m)| self.gone_row(n, m))
    }

    /// Whether row `n`, `m`, is gone: silent past `evict.after`, full
    /// past it (HEAL 2.11), or named by a gone hint while this server's
    /// own link to it is down. This server's own row never is.
    fn gone_row(&self, n: u32, m: &Machine) -> bool {
        if n == 0 {
            return false;
        }
        if m.gone || m.full_past {
            return true;
        }
        // `planner-hints.2`: a gone hint taken makes the machine gone at
        // once. Off, hints are passed over. `planner-hints.1`: only while
        // the leader's own link to it is down. Off, whatever its link.
        !self.hinted.is_empty()
            && self.hinted.contains(&m.peer)
            && rule!("planner-hints.2", true, off = false)
            && rule!("planner-hints.1", m.link.is_none(), off = true)
    }

    /// Whether this server's own link reached row `n`, `m`, within
    /// `evict.after`; this server's own row always.
    fn reached(&self, f: &Facts<'_>, n: u32, m: &Machine) -> bool {
        n == 0 || m.reached.is_some_and(|at| f.now <= at.saturating_add(self.opts.evict_ms))
    }
}

/// `watchdog.2`: whether seat `s`'s last answer said its main thread is
/// stalled, so it takes no transfer. Off, it takes one too.
#[inline]
fn said_stalled(s: &Seat) -> bool {
    rule!("watchdog.2", s.stalled, off = false)
}

/// Machine `x`'s row and its number, if the table holds one.
fn row<'a>(f: &Facts<'a>, x: u64) -> Option<(u32, &'a Machine)> {
    let n = f.machines.server(x)?;
    f.machines.get(n).map(|m| (n, m))
}

/// Whether `x` is a voter of the group.
fn voter(f: &Facts<'_>, x: u64) -> bool {
    f.voters.binary_search(&x).is_ok()
}

/// Whether `x` is in the group's config.
fn member(f: &Facts<'_>, x: u64) -> bool {
    f.voters.binary_search(&x).is_ok() || f.learners.binary_search(&x).is_ok()
}

/// Whether two short lists of peers are the same, compared word by word:
/// a slice compare calls the C library's `memcmp`, which costs more than
/// the step's every other read for lists of three (`tests/heal_speed.rs`).
#[inline]
fn same(a: &[u64], b: &[u64]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x == y)
}

/// Whether row `n`, `m`, said it is retiring; this server's own never
/// does here (its leave hands its leadership over first, HEAL 2.7).
fn retiring(n: u32, m: &Machine) -> bool {
    n != 0 && m.says & RETIRING != 0
}

/// A machine's load as a key, the quietest least: its copies, its room
/// short of full, its peer id.
type Rank = (u64, u8, u64);

/// A machine's load as a key, the quietest least: a machine a directory
/// listed before one no listing named (whose load the leader does not
/// know), then the fewest copies, then the most room, then the lower peer
/// id.
fn rank(f: &Facts<'_>, n: u32, m: &Machine) -> Rank {
    match f.codes.listed_at(n) {
        Some(_) => (m.copies.min(NEVER - 1), u8::MAX - m.room, m.peer),
        None => (NEVER, u8::MAX, m.peer),
    }
}

/// What the preferred member's ask reads (HEAL 2.6, "The preferred
/// member's ask"): one copy's facts, as its thread holds them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PullFacts {
    /// The time, in milliseconds of the steady clock.
    pub now: u64,
    /// This server's peer id.
    pub me: u64,
    /// The group's preferred member, as this thread's home table names it;
    /// 0 for none.
    pub preferred: u64,
    /// Whether this copy is a voter of the group.
    pub voter: bool,
    /// The leader this copy knows; 0 for none.
    pub leader: u64,
    /// This copy's applied index.
    pub applied: u64,
    /// The commit index this copy knows.
    pub commit: u64,
    /// Whether this server says it is draining or retiring, or that its
    /// disk is full (HEAL 2.11); `planner-hints.6`'s marker reads it.
    pub leaving: bool,
    /// Whether this server's main thread is stalled, as the front's
    /// verdict has reached this thread (`watch.rs`).
    pub stalled: bool,
}

/// What the preferred member's ask gives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PullOut {
    /// An ask of the front for a place (kind 23 form 15, a draft), with
    /// the copy's recent writes.
    Ask {
        /// The copy's recent writes.
        writes: u64,
    },
    /// A `TRANSFER` to this machine, the leader the copy knows (HEAL 3.3).
    Transfer {
        /// The leader.
        to: u64,
    },
    /// The place given back to the front (kind 23 form 17, a draft).
    Return,
    /// The ask withdrawn from the front, its copy closed while it waited
    /// (kind 23 form 18, a draft).
    Withdraw,
}

/// Where the preferred member's ask stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PullState {
    /// It does not want the leadership, or has not looked yet.
    Idle,
    /// It has wanted the leadership at every step since this time.
    Settling {
        /// When it started to want it.
        since: u64,
    },
    /// It asked the front for a place and waits for its grant.
    Waiting,
    /// It holds a place, granted at this time, and asked the leader.
    Holding {
        /// When the place was granted.
        since: u64,
    },
}

/// One copy's ask for its group's leadership, while this server is the
/// group's preferred member (HEAL 2.6, "The preferred member's ask").
/// Pure state: Node steps it at each fact it reads and when it falls due,
/// and hands its outputs to the front and to the leader.
#[derive(Clone, Debug)]
pub struct Pull {
    settle_ms: u64,
    won_ms: u64,
    state: PullState,
    /// When it next needs a step with no new fact; [`NEVER`] for never.
    due: u64,
    /// Its recent writes, as of `epoch`, the time shifted right by 10.
    writes: u64,
    epoch: u64,
}

impl Pull {
    /// A copy's ask, idle.
    #[must_use]
    pub fn new(opts: Opts) -> Pull {
        Pull { settle_ms: opts.settle_ms, won_ms: opts.won_ms, state: PullState::Idle, due: NEVER, writes: 0, epoch: 0 }
    }

    /// The ask's step, at a fact it reads or when [`Pull::due`]: at most
    /// one output. A step that does not want the leadership makes a
    /// settling copy idle and gives back a place held; a waiting copy waits
    /// on for its grant. A copy that has wanted it at every step for
    /// `settle.ms` asks the front for a place.
    pub fn step(&mut self, f: &PullFacts) -> Option<PullOut> {
        let wants = wants(f);
        match self.state {
            PullState::Idle => {
                if wants {
                    self.settle(f.now);
                }
                None
            }
            PullState::Settling { since } => {
                if !wants {
                    self.idle();
                    return None;
                }
                // `handback.1`: it asks once it has wanted the leadership
                // for `settle.ms`. Off, at its next step.
                if !rule!("handback.1", f.now >= since.saturating_add(self.settle_ms), off = true) {
                    return None;
                }
                self.to(PullState::Waiting);
                Some(PullOut::Ask { writes: self.writes(f.now) })
            }
            PullState::Waiting => None,
            PullState::Holding { since } => {
                // `handback.4`: a place not won within `won` is given
                // back. Off, it is held on.
                let late = rule!("handback.4", f.now >= since.saturating_add(self.won_ms), off = false);
                if wants && !late {
                    return None;
                }
                self.back(wants, f.now);
                Some(PullOut::Return)
            }
        }
    }

    /// The front granted a place: the `TRANSFER` to send, to the leader
    /// this copy knows, if it waits and still wants the leadership; else
    /// the place given back at once.
    pub fn granted(&mut self, f: &PullFacts) -> PullOut {
        if self.state != PullState::Waiting {
            return PullOut::Return;
        }
        if !wants(f) {
            self.idle();
            return PullOut::Return;
        }
        self.to(PullState::Holding { since: f.now });
        PullOut::Transfer { to: f.leader }
    }

    /// Whether a `TIMEOUT-NOW` that reaches this copy is stepped into its
    /// Raft: `hand_back` is its bit, `leaving` and `stalled` this server's
    /// state now. The two fixes of the elections model are here.
    #[inline]
    #[must_use]
    pub fn takes(&self, hand_back: bool, leaving: bool, stalled: bool) -> bool {
        // `planner-hints.6`: a copy that says draining or retiring drops
        // every one, so a drain that starts while it is on its way does
        // not win the group (the first fix). Off, it takes it.
        if rule!("planner-hints.6", leaving, off = false) {
            return false;
        }
        // `watchdog.2`: so does a stalled one. Off, it takes it.
        if rule!("watchdog.2", stalled, off = false) {
            return false;
        }
        // `handback.3`: a hand-back's only while the copy holds a place,
        // so a late one, or one a crashed life asked for, cannot pull past
        // the cap (the second fix). Off, whatever it holds.
        !hand_back || rule!("handback.3", matches!(self.state, PullState::Holding { .. }), off = true)
    }

    /// The copy applied `n` writes at `now`. A write at a time before the
    /// last one's counts as at the last's.
    #[inline]
    pub fn wrote(&mut self, n: u64, now: u64) {
        let epoch = now >> 10;
        if epoch > self.epoch {
            self.writes = halved(self.writes, epoch - self.epoch);
            self.epoch = epoch;
        }
        self.writes = self.writes.saturating_add(n);
    }

    /// The copy's recent writes at `now`: each write counts one, and the
    /// count halves each 1,024 ms.
    #[must_use]
    pub fn writes(&self, now: u64) -> u64 {
        halved(self.writes, (now >> 10).saturating_sub(self.epoch))
    }

    /// When the ask next needs a step with no new fact: a settle's end or
    /// a give-up's time; `u64::MAX` for never, while idle or waiting. Node
    /// compares it with the time at a tick, one field read.
    #[inline]
    #[must_use]
    pub fn due(&self) -> u64 {
        self.due
    }

    /// Where the ask stands.
    #[must_use]
    pub fn state(&self) -> PullState {
        self.state
    }

    /// The copy goes, its group closed or its copy removed: what Node
    /// sends the front for it. A place it holds is given back; an ask that
    /// waits is withdrawn, so its grant costs no round trip and holds no
    /// live ask back. A grant already on its way comes to a thread with no
    /// copy, which gives it back at once.
    pub fn close(&mut self) -> Option<PullOut> {
        let out = match self.state {
            PullState::Holding { .. } => Some(PullOut::Return),
            PullState::Waiting => Some(PullOut::Withdraw),
            PullState::Idle | PullState::Settling { .. } => None,
        };
        self.idle();
        out
    }

    fn settle(&mut self, now: u64) {
        self.to(PullState::Settling { since: now });
    }

    fn idle(&mut self) {
        self.to(PullState::Idle);
    }

    /// The ask moves to `state`, and its due with it: the one place
    /// either changes, so a due never stands for a state left behind.
    fn to(&mut self, state: PullState) {
        self.state = state;
        self.due = match state {
            PullState::Idle | PullState::Waiting => NEVER,
            PullState::Settling { since } => since.saturating_add(self.settle_ms),
            PullState::Holding { since } => since.saturating_add(self.won_ms),
        };
    }

    /// After a return: it settles again from the start while it wants the
    /// leadership.
    fn back(&mut self, wants: bool, now: u64) {
        if wants {
            self.settle(now);
        } else {
            self.idle();
        }
    }
}

/// Whether a copy with facts `f` wants its group's leadership (HEAL 2.6):
/// it is the preferred member, a voter, not the leader, knows a leader,
/// has applied all it knows committed, and says neither draining nor
/// retiring nor is stalled.
fn wants(f: &PullFacts) -> bool {
    f.preferred == f.me
        && f.me != 0
        // `handback.2`: only a voter pulls the leadership back. Off, a
        // learner too.
        && rule!("handback.2", f.voter, off = true)
        && f.leader != f.me
        && f.leader != 0
        && f.applied >= f.commit
        // `planner-hints.6`: never while this server says draining or
        // retiring. Off, then too.
        && !rule!("planner-hints.6", f.leaving, off = false)
        // `watchdog.2`: never while its main thread is stalled. Off, then
        // too.
        && !rule!("watchdog.2", f.stalled, off = false)
}

/// `n` halved `times` times.
fn halved(n: u64, times: u64) -> u64 {
    if times >= 64 {
        0
    } else {
        n >> times
    }
}

/// A group, among every resource's: the key of a place.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Key {
    /// The resource's number.
    pub resource: u64,
    /// The group's number.
    pub group: u16,
}

/// An ask's rank at the front (HEAL 2.6, "Busiest first, as time
/// passes"), fixed when the front takes it: 0 for no recent writes; else
/// `now`, plus 1, plus the log of the writes, base 2, in 1,024ths (1,024 k
/// for a top bit k, plus the ten bits after it). A count halves each
/// 1,024 ms as the time gains 1,024, so two ranks compare as their counts
/// would at any later time.
fn busy(writes: u64, now: u64) -> u64 {
    if writes == 0 {
        return 0;
    }
    let k = writes.ilog2();
    let tail = if k >= 10 { writes >> (k - 10) } else { writes << (10 - k) };
    now.saturating_add(1).saturating_add(u64::from(k) * 1_024 + (tail & 1_023))
}

/// An ask the front holds: its group, and one number that orders it, its
/// rank ([`busy`]) in the high half and its order counted down in the
/// low, so the higher rank comes first, the earlier of equals, by one
/// compare.
#[derive(Clone, Copy, Debug)]
struct Asked {
    key: Key,
    first: u128,
}

impl PartialEq for Asked {
    fn eq(&self, o: &Asked) -> bool {
        self.first == o.first
    }
}

impl Eq for Asked {}

impl PartialOrd for Asked {
    fn partial_cmp(&self, o: &Asked) -> Option<core::cmp::Ordering> {
        Some(self.cmp(o))
    }
}

impl Ord for Asked {
    fn cmp(&self, o: &Asked) -> core::cmp::Ordering {
        self.first.cmp(&o.first)
    }
}

/// The front thread's count of the places this server's copies hold, at
/// most the cap (HEAL 2.6, "The front's count"). It frees a place only at
/// its return, never by its own clock: the asking thread's time-out
/// returns it, so the count is the places held plus the returns on their
/// way (the elections model's `CountRight`).
#[derive(Clone, Debug)]
pub struct Cap {
    most: u32,
    /// The places granted and not yet given back.
    held: Vec<Key>,
    /// The asks not yet granted, the next grant on top.
    waiting: BinaryHeap<Asked>,
    seq: u64,
}

impl Cap {
    /// A count that holds no place, its cap `most`.
    #[must_use]
    pub fn new(most: u32) -> Cap {
        Cap { most, held: Vec::new(), waiting: BinaryHeap::new(), seq: 0 }
    }

    /// A copy asks for a place, with its recent writes, at `now`, the time
    /// the front takes it. An ask made twice is kept twice: each grant
    /// comes back as a return.
    pub fn ask(&mut self, key: Key, writes: u64, now: u64) {
        // `handback.3`: the busiest first, by recent writes as time
        // passes, the earliest of equals. Off, every ask ranks the same:
        // the earliest first.
        let rank = rule!("handback.3", busy(writes, now), off = 0);
        let first = (u128::from(rank) << 64) | u128::from(u64::MAX - self.seq);
        self.waiting.push(Asked { key, first });
        self.seq += 1;
    }

    /// A place given back: false for a key that holds none, which changes
    /// nothing.
    pub fn returned(&mut self, key: Key) -> bool {
        match self.held.iter().position(|&k| k == key) {
            Some(k) => {
                self.held.swap_remove(k);
                true
            }
            None => false,
        }
    }

    /// A closed copy's ask withdrawn: true when an ask of `key` waited,
    /// which goes; false when none did, as it was granted first, which
    /// changes nothing. A group's hand-offs come in order and a key is
    /// never used again in a life (SHELL 2.15), so the ask that waits is
    /// the closed copy's.
    pub fn withdrawn(&mut self, key: Key) -> bool {
        let before = self.waiting.len();
        let mut gone = false;
        self.waiting.retain(|a| {
            let this = !gone && a.key == key;
            gone |= this;
            !this
        });
        self.waiting.len() < before
    }

    /// The next grant: the busiest waiting ask, the earliest of equals,
    /// while fewer than the cap are held (`handback.3`). Node calls it
    /// after each input until it gives none.
    pub fn grant(&mut self) -> Option<Key> {
        // `handback.3`: at most the cap held. Off, no cap.
        if self.waiting.is_empty() || !rule!("handback.3", self.held.len() < ix(self.most), off = true) {
            return None;
        }
        let key = self.waiting.pop()?.key;
        self.held.push(key);
        Some(key)
    }

    /// How many places are held: granted and not yet given back.
    #[must_use]
    pub fn held(&self) -> u32 {
        u32::try_from(self.held.len()).unwrap_or(u32::MAX)
    }

    /// How many asks wait.
    #[must_use]
    pub fn waiting(&self) -> u32 {
        u32::try_from(self.waiting.len()).unwrap_or(u32::MAX)
    }

    /// The room its lists hold, in bytes.
    #[cfg(feature = "tally")]
    #[must_use]
    pub fn room(&self) -> u64 {
        use crate::tally::cap;
        let room = size_of::<Asked>().saturating_mul(self.waiting.capacity());
        let waiting = u64::try_from(room).unwrap_or(u64::MAX);
        cap(&self.held) + waiting
    }
}
