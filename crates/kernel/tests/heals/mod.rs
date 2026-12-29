//! Growth's, healing's and the hand-back's rows (spec/HEAL.md 2.4, 2.5 and
//! 2.6): each row a world, a step of `kernel::heal::Heal` on it, and the
//! one change the step must give. A row returns `Err` naming what it found
//! when the step gives something else, so a planted mistake can be told by
//! the rows it turns red (`tests/heal.rs`).
//!
//! A world ([`W`]) is written in words: this server, the group's config,
//! its stored placement, its group's record in the home table, and each
//! other machine's state (reached by a link up or down, listed by a
//! directory and never reached, or gone), what its pings say, its load and
//! whether it can run the resource's code. [`W::build`] makes the kernel's
//! tables from it the way Node will: the table of machines fed listings,
//! links, pings and ticks; the home table and the group's own records fed
//! the records' bytes, written by `wire`'s writers; the follower's answers.
//!
//! Beside the rows, a plain model of HEAL 2.5's order ([`model`]), written
//! from the page's words with nothing of the kernel's: it reads the world's
//! words, never the tables. A model written beside the code can share its
//! mistakes and sees one step alone, so apart from it [`props`] holds the
//! page's safety properties on drawn runs of inputs: what a change may
//! never be, not which change.
//!
//! The hand-back's rows (HEAL 2.6) are in [`backs`]: the leader's half on
//! the same worlds, with an ask, a lead hint, the preferred member the
//! home table names and the answers' stalled flag; the preferred member's
//! ask (`Pull`) and the front's count (`Cap`) alone; and, in [`pulls`], one
//! member's threads and front run through drawn hand-offs and frames.

#![allow(dead_code)]

pub mod backs;
#[path = "../common/draw.rs"]
mod draw;
pub mod props;
pub mod pulls;
#[path = "../common/records.rs"]
pub mod records;
pub mod rows;

use alloc::collections::BTreeMap;
pub use draw::Seeded as Draw;

use kernel::heal::{Facts, Fx, Heal, Opts, Out, Words};
use kernel::home::{Home, Own};
use kernel::members::{self, Host, Machines, Who, DRAINING, FULL, RETIRING};
pub use records::{placement, record};
pub use rule::plants::{hold, same, Table};
use wire::link_heal::{self, Link, Machine as Listed};
use wire::system::{put_group, put_settings, Gate, GroupKind, GroupRecord, Settings};

/// `evict.after`, two heartbeat intervals, a dial's time; in milliseconds.
pub const EVICT: u64 = 600_000;
pub const ANSWER: u64 = 200;
pub const AGAIN: u64 = 1_000;
/// The steady clock at the table's first tick, and at each row's step:
/// past `evict.after` since the first, so a machine silent since then is
/// gone.
pub const T0: u64 = 7_000_000;
pub const NOW: u64 = T0 + EVICT + 100_000;
/// `settle.ms`, and `won`: `election.ms` plus the most of its jitter.
pub const SETTLE: u64 = 30_000;
pub const WON: u64 = 2_500;
/// `leave.ms`: from a leave's first ask, how long its leader waits before
/// it removes a dead voter for it (`clean-stop.5`).
pub const LEAVE: u64 = 20_000;

/// The step's times.
pub const OPTS: Opts = Opts { evict_ms: EVICT, answer_ms: ANSWER, again_ms: AGAIN, won_ms: WON };

/// The resource's allowed code hash, and one it does not allow.
pub const HASH: [u8; 16] = [0x5a; 16];
pub const OTHER: [u8; 16] = [0x77; 16];

/// The machines a world may name, by letter: `A` has the lowest peer id,
/// and each next letter a higher one.
pub const A: u8 = 0;
pub const B: u8 = 1;
pub const C: u8 = 2;
pub const D: u8 = 3;
pub const E: u8 = 4;
pub const F: u8 = 5;
pub const G: u8 = 6;
pub const H: u8 = 7;
/// How many letters there are.
pub const LETTERS: u8 = 8;

/// Each letter's member name and disk id, rising by peer id: names of
/// sixteen bytes of `k` for `k` from 1, put in the order of their peer ids
/// as SHAPES 2 makes them (FNV-1a 64 over the name, then the disk id).
pub fn who(letter: u8) -> Who {
    let mut all: Vec<(u64, Who)> = (1u8..=LETTERS)
        .map(|k| {
            let w = Who { name: [k; 16], disk: [k; 16] };
            (members::peer_id(&w.name, &w.disk), w)
        })
        .collect();
    all.sort_by_key(|&(p, _)| p);
    all[usize::from(letter)].1
}

/// A letter's peer id.
pub fn peer(letter: u8) -> u64 {
    let w = who(letter);
    members::peer_id(&w.name, &w.disk)
}

/// Peer ids' letters.
pub fn letter(peer_id: u64) -> u8 {
    (0..LETTERS).find(|&l| peer(l) == peer_id).unwrap_or(u8::MAX)
}

/// Letters' peer ids, in their order.
pub fn peers(letters: &[u8]) -> Vec<u64> {
    letters.iter().map(|&l| peer(l)).collect()
}

/// A machine's state at [`NOW`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum St {
    /// Its link is up, and its last frame came this many milliseconds ago.
    Up(u64),
    /// Its link is down; its last frame came this many milliseconds ago,
    /// within `evict.after`.
    Down(u64),
    /// A directory listed it; no link has reached it.
    Listed,
    /// Silent past `evict.after`: gone.
    Gone,
    /// Gone, and a directory listed it again just before now: it is
    /// alive behind a cut, or the directory has not noticed yet.
    GoneListed,
}

/// Another machine, as the world names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct M {
    pub st: St,
    /// What its last `PING` said: [`RETIRING`], [`FULL`].
    pub says: u8,
    /// Its load, as a directory listed it.
    pub copies: u64,
    pub room: u8,
    /// Whether it said it can run the allowed hash.
    pub code: bool,
    /// Whether its address is known.
    pub address: bool,
    /// When this server last asked to dial it, so many milliseconds ago.
    pub dialled: Option<u64>,
    /// Whether a directory's listing named it; one that is up or down and
    /// no listing named is known by its `HELLO` alone: no load, no
    /// address.
    pub listed: bool,
}

/// A live machine with a link up, its last frame now, empty, able to run
/// the code, its address known.
pub const UP: M =
    M { st: St::Up(0), says: 0, copies: 0, room: 0, code: true, address: true, dialled: None, listed: true };

impl M {
    /// Whether a directory's listing named it: a machine only listed, or
    /// gone, is known by a listing alone.
    #[must_use]
    pub fn named(&self) -> bool {
        self.listed || !matches!(self.st, St::Up(_) | St::Down(_))
    }

    /// Whether its address is known: a listing gives it.
    #[must_use]
    pub fn dialable(&self) -> bool {
        self.address && self.named()
    }
}

/// The group's record in the home table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rec {
    pub voters: Vec<u8>,
    pub learners: Vec<u8>,
    pub placement: Vec<u8>,
    /// Whether it took a first placement: then it was written by founding,
    /// a first placement and an update at `at`; else by founding alone,
    /// with no learner and `at` 0.
    pub placed: bool,
    pub at: u64,
}

/// A record written by founding alone: `voters`, the placement `placement`.
pub fn founded(voters: &[u8], placement: &[u8]) -> Rec {
    Rec { voters: voters.to_vec(), learners: Vec::new(), placement: placement.to_vec(), placed: false, at: 0 }
}

/// A record that took a first placement and then an update at `at`.
pub fn updated(voters: &[u8], learners: &[u8], placement: &[u8], at: u64) -> Rec {
    Rec { voters: voters.to_vec(), learners: learners.to_vec(), placement: placement.to_vec(), placed: true, at }
}

/// A world, in words.
#[derive(Clone, Debug)]
pub struct W {
    /// This server, the group's leader.
    pub me: u8,
    /// Whether `hosts` numbers the table's rows (HEAL 2.1, "The table's
    /// rows"): this server and each machine but those only listed, by
    /// letter, so this server's own row need not be the first.
    pub hosts: bool,
    /// How many groups the resource has: the group is group 0, and while
    /// it has no record, 1 here means the resource's table has none.
    pub groups: u16,
    /// The group's config, as its last applied config entry left it, and
    /// whether it is joint: growth's joint change applied, Raft's leave of
    /// it not yet.
    pub voters: Vec<u8>,
    pub learners: Vec<u8>,
    pub joint: bool,
    /// Its stored placement, in its order.
    pub placement: Vec<u8>,
    /// Its record in the home table; none while the table has none.
    pub record: Option<Rec>,
    /// Every machine but this server: a machine the config or the
    /// placement names and this list does not is [`UP`].
    pub machines: BTreeMap<u8, M>,
    /// Each follower's answer: its match index and how long ago it came,
    /// none for no answer; one this list does not name holds the commit
    /// index and answered now.
    pub answers: BTreeMap<u8, (u64, Option<u64>)>,
    /// The own-log indexes of the config entry and of the placement entry.
    pub config_at: u64,
    pub placed_at: u64,
    pub applied: u64,
    pub commit: u64,
    /// The index of the change in flight, if one was proposed.
    pub busy: Option<u64>,
    /// A planner's hints.
    pub gone_hints: Vec<u8>,
    pub place_hint: Option<Vec<u8>>,
    /// The preferred member a lead hint's record (kind 4) made the group's
    /// record name; none for the one its first placement picked.
    pub preferred: Option<u8>,
    /// A hand-back ask (`TRANSFER`) kept: its asker, and how long ago it
    /// came.
    pub ask: Option<(u8, u64)>,
    /// A planner's lead hint kept, naming this machine.
    pub lead_hint: Option<u8>,
    /// The followers whose last answer said their main thread is stalled.
    pub stalled: Vec<u8>,
}

/// A group of three voters, `A` leading, placed on the three, its record
/// the same, every machine live: a group with nothing to heal.
pub fn healthy() -> W {
    W {
        me: A,
        hosts: false,
        groups: 1,
        voters: vec![A, B, C],
        learners: Vec::new(),
        joint: false,
        placement: vec![A, B, C],
        record: Some(updated(&[A, B, C], &[], &[A, B, C], 10)),
        machines: BTreeMap::new(),
        answers: BTreeMap::new(),
        config_at: 10,
        placed_at: 9,
        applied: 12,
        commit: 12,
        busy: None,
        gone_hints: Vec::new(),
        place_hint: None,
        preferred: None,
        ask: None,
        lead_hint: None,
        stalled: Vec::new(),
    }
}

/// A group founded on `A` alone, its record founding's, placed on `A`.
pub fn founding() -> W {
    W {
        voters: vec![A],
        placement: vec![A],
        record: Some(founded(&[A], &[A])),
        config_at: 1,
        placed_at: 1,
        applied: 1,
        commit: 1,
        ..healthy()
    }
}

impl W {
    /// Machine `l` is `m`.
    #[must_use]
    pub fn with(mut self, l: u8, m: M) -> W {
        self.machines.insert(l, m);
        self
    }

    /// Machine `l` is in state `st`, as [`UP`] in all else.
    #[must_use]
    pub fn st(self, l: u8, st: St) -> W {
        let m = self.m(l);
        self.with(l, M { st, ..m })
    }

    /// Machine `l` says `says`.
    #[must_use]
    pub fn says(self, l: u8, says: u8) -> W {
        let m = self.m(l);
        self.with(l, M { says, ..m })
    }

    /// Machine `l` holds `copies` copies and `room` room.
    #[must_use]
    pub fn load(self, l: u8, copies: u64, room: u8) -> W {
        let m = self.m(l);
        self.with(l, M { copies, room, ..m })
    }

    /// Follower `l` holds `matched` and answered `age` ago.
    #[must_use]
    pub fn answer(mut self, l: u8, matched: u64, age: Option<u64>) -> W {
        self.answers.insert(l, (matched, age));
        self
    }

    /// Machine `l` as the world names it: [`UP`] unless the list says.
    pub fn m(&self, l: u8) -> M {
        self.machines.get(&l).copied().unwrap_or(UP)
    }

    /// Every machine the world names but this server, rising.
    pub fn others(&self) -> Vec<u8> {
        let mut all: Vec<u8> = self.machines.keys().copied().collect();
        all.extend(&self.voters);
        all.extend(&self.learners);
        all.extend(&self.placement);
        if let Some(r) = &self.record {
            all.extend(&r.voters);
            all.extend(&r.learners);
            all.extend(&r.placement);
        }
        all.extend(&self.gone_hints);
        if let Some(h) = &self.place_hint {
            all.extend(h);
        }
        all.extend(self.preferred);
        all.extend(self.ask.map(|(l, _)| l));
        all.extend(self.lead_hint);
        all.extend(&self.stalled);
        all.retain(|&l| l != self.me);
        all.sort_unstable();
        all.dedup();
        all
    }

    /// The kernel's tables, made from the words as Node will make them.
    pub fn build(&self) -> Built {
        let me = who(self.me);
        let others = self.others();
        let address = |l: u8| format!("10.0.0.{l}:7000");
        let hosted: Vec<(u8, String)> = (0..LETTERS)
            .filter(|&l| self.hosts && (l == self.me || (others.contains(&l) && self.m(l).st != St::Listed)))
            .map(|l| (l, if l == self.me || self.m(l).dialable() { address(l) } else { String::new() }))
            .collect();
        let hosts: Vec<Host<'_>> = hosted
            .iter()
            .map(|(l, a)| Host { name: who(*l).name, address: a, peer: peer(*l), disk: Some(who(*l).disk) })
            .collect();
        let mut t =
            Machines::new(&members::Opts { me, address: "me:7000", hosts: &hosts, evict_ms: EVICT, dial_ms: AGAIN });
        let mut mfx = members::Fx::new();
        t.tick(T0, &mut mfx);
        let list = |ls: &[u8]| -> Vec<u8> {
            let addresses: Vec<String> =
                ls.iter().map(|&l| if self.m(l).address { address(l) } else { String::new() }).collect();
            let entries: Vec<Listed<'_>> = ls
                .iter()
                .zip(&addresses)
                .map(|(&l, a)| {
                    let m = self.m(l);
                    Listed { peer: peer(l), address: a, copies: m.copies, room: m.room, hashes: &[] }
                })
                .collect();
            let mut out = Vec::new();
            link_heal::put_listing_machines(&mut out, 4, &entries).unwrap();
            out
        };
        let take = |t: &mut Machines, bytes: &[u8], at: u64, mfx: &mut members::Fx| match link_heal::read(
            bytes[0],
            bytes[1],
            &bytes[6..],
        )
        .expect("a listing reads")
        {
            Link::ListingMachines { machines, .. } => t.listing(&machines, at, mfx),
            other => panic!("a listing of machines, not {other:?}"),
        };
        // The gone ones are listed at the first tick and never heard from.
        let gone: Vec<u8> =
            others.iter().copied().filter(|&l| matches!(self.m(l).st, St::Gone | St::GoneListed)).collect();
        if !gone.is_empty() {
            take(&mut t, &list(&gone), T0, &mut mfx);
        }
        // The rest are listed just before now, and the gone ones a
        // directory still lists; those reached, by a link.
        let rest: Vec<u8> =
            others.iter().copied().filter(|&l| !matches!(self.m(l).st, St::Gone | St::GoneListed)).collect();
        let listed: Vec<u8> =
            others.iter().copied().filter(|&l| self.m(l).st != St::Gone && self.m(l).named()).collect();
        if !listed.is_empty() {
            take(&mut t, &list(&listed), NOW - 1_000, &mut mfx);
        }
        for (link, &l) in (1u32..).zip(&rest) {
            let m = self.m(l);
            let (age, down) = match m.st {
                St::Up(age) => (age, false),
                St::Down(age) => (age, true),
                _ => continue,
            };
            let n = t.up(link, who(l), NOW - age, &mut mfx).expect("a HELLO taken");
            if m.says != 0 {
                t.ping(n, m.says, NOW - age, &mut mfx);
            }
            if down {
                t.down(n, link);
            }
        }
        for &l in &others {
            if let (Some(age), Some(n)) = (self.m(l).dialled, t.server(peer(l))) {
                t.reach(n, NOW - age, &mut mfx);
            }
        }
        t.tick(NOW, &mut mfx);
        let mut words = Words::new();
        words.said(t.me(), &HASH);
        for &l in &others {
            if let Some(n) = t.server(peer(l)) {
                let hash: &[u8] = if self.m(l).code { &HASH } else { &OTHER };
                match self.m(l) {
                    m if !m.named() => words.said(n, hash),
                    M { st: St::Gone, .. } => words.listed(n, hash, T0),
                    _ => words.listed(n, hash, NOW - 1_000),
                }
            }
        }
        let home = self.home();
        let mut own = Own::new(0);
        if !self.placement.is_empty() {
            own.apply(self.placed_at, &placement(&peers(&self.placement))).expect("a placement record");
        }
        let mut heal = Heal::new(OPTS);
        heal.lead(self.applied);
        if let Some(b) = self.busy {
            heal.proposed(b);
        }
        for &l in self.voters.iter().chain(&self.learners).filter(|&&l| l != self.me) {
            let (matched, age) = self.answers.get(&l).copied().unwrap_or((self.commit, Some(0)));
            if let Some(age) = age {
                heal.answer(peer(l), matched, self.stalled.contains(&l), NOW - age);
            }
        }
        if let Some((l, age)) = self.ask {
            heal.asked(peer(l), NOW - age);
        }
        if let Some(l) = self.lead_hint {
            heal.lead_hint(peer(l));
        }
        for &l in &self.gone_hints {
            heal.gone_hint(peer(l));
        }
        if let Some(h) = &self.place_hint {
            heal.place_hint(&peers(h));
        }
        Built {
            machines: t,
            words,
            home,
            own,
            heal,
            fx: Fx::new(),
            voters: peers(&self.voters),
            learners: peers(&self.learners),
            joint: self.joint,
            config_at: self.config_at,
            applied: self.applied,
            commit: self.commit,
        }
    }

    /// The home table: the settings and each group's founding record in
    /// the first entry; the group's first placement and its update after.
    /// Panics when the record it holds is not the world's.
    fn home(&self) -> Home {
        let mut home = Home::new();
        home.apply(1, &settings()).expect("a settings record");
        if let Some(r) = &self.record {
            let first = if r.placed { r.voters[..1].to_vec() } else { r.placement.clone() };
            let voters = if r.placed { &r.voters[..1] } else { &r.voters[..] };
            home.apply(1, &group(0, GroupKind::Founding, voters, &[], &first, 0)).expect("a founding record");
        }
        for g in 1..self.groups {
            home.apply(1, &group(g, GroupKind::Founding, &[self.me], &[], &[self.me], 0)).expect("a founding record");
        }
        if let Some(r) = &self.record {
            if r.placed {
                home.apply(2, &group(0, GroupKind::FirstPlacement, &[], &[], &r.placement, 0)).expect("a placement");
                home.apply(3, &group(0, GroupKind::Update, &r.voters, &r.learners, &r.placement, r.at))
                    .expect("an update");
            }
            if let Some(l) = self.preferred {
                home.apply(4, &hint(0, l)).expect("a lead hint's record");
            }
            let got = home.record(0).expect("the group's record");
            assert_eq!(
                (letters(got.voters), letters(got.learners), letters(got.placement), got.placed, got.at),
                (r.voters.clone(), r.learners.clone(), r.placement.clone(), r.placed, r.at),
                "the home table holds the world's record"
            );
            let preferred = (got.preferred != 0).then(|| letter(got.preferred));
            assert_eq!(preferred, self.prefers(), "the home table names the world's preferred member");
        }
        home
    }

    /// The preferred member the group's record names: a lead hint's, or
    /// the one its first placement picked, the placement's lowest peer id
    /// while no group's record names another (HEAL 2.2); none before a
    /// first placement or with no record.
    pub fn prefers(&self) -> Option<u8> {
        let r = self.record.as_ref()?;
        self.preferred.or_else(|| if r.placed { r.placement.iter().copied().min() } else { None })
    }
}

/// Peer ids' letters, in their order.
pub fn letters(ps: &[u64]) -> Vec<u8> {
    ps.iter().map(|&p| letter(p)).collect()
}

/// The settings record: version 1, options an empty object, the allowed
/// hash alone, the gate open.
pub fn settings() -> Vec<u8> {
    let options = [wire::value::OBJECT, 0];
    let mut body = Vec::new();
    put_settings(&mut body, &Settings { version: 1, options: &options, hashes: &HASH, gate: Gate::Open });
    record(&body)
}

/// A group record of group `g`, its leader hint this server's.
pub fn group(g: u16, kind: GroupKind, voters: &[u8], learners: &[u8], placement: &[u8], at: u64) -> Vec<u8> {
    let (v, l, p) = (peers(voters), peers(learners), peers(placement));
    let leader = v.first().copied().unwrap_or(0);
    let mut body = Vec::new();
    put_group(
        &mut body,
        &GroupRecord {
            group: g,
            incarnation: 0,
            voters: &v,
            learners: &l,
            leader,
            placement: &p,
            preferred: 0,
            kind,
            at,
        },
    );
    record(&body)
}

/// A lead hint's record of group `g` (SHAPES 8, kind 4), naming `l` its
/// preferred member.
pub fn hint(g: u16, l: u8) -> Vec<u8> {
    let mut body = Vec::new();
    put_group(
        &mut body,
        &GroupRecord {
            group: g,
            incarnation: 0,
            voters: &[],
            learners: &[],
            leader: 0,
            placement: &[],
            preferred: peer(l),
            kind: GroupKind::LeadHint,
            at: 0,
        },
    );
    record(&body)
}

/// The kernel's tables of a world, and its heal.
pub struct Built {
    pub machines: Machines,
    pub words: Words,
    pub home: Home,
    pub own: Own,
    pub heal: Heal,
    pub fx: Fx,
    pub voters: Vec<u64>,
    pub learners: Vec<u64>,
    pub joint: bool,
    pub config_at: u64,
    pub applied: u64,
    pub commit: u64,
}

/// What a step gave, in letters: a change, or nothing while waiting
/// (`Wait`), or nothing at rest (`Rest`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Got {
    Place(Vec<u8>),
    First(Vec<u8>),
    Learner(u8),
    Promote(u8),
    /// Two learners made voters by one joint change.
    Grow(u8, u8),
    Demote(u8),
    Remove(u8),
    Update(u64),
    Dial(u8),
    /// A transfer to this voter, with the hand-back bit or not.
    Transfer(u8, bool),
    /// A lead hint's record naming this machine.
    Hint(u8),
    Wait,
    Rest,
}

impl Built {
    /// The facts at `now`.
    pub fn facts(&self, now: u64) -> Facts<'_> {
        Facts {
            now,
            voters: &self.voters,
            learners: &self.learners,
            joint: self.joint,
            config_at: self.config_at,
            applied: self.applied,
            commit: self.commit,
            machines: &self.machines,
            words: &self.words,
            home: &self.home,
            own: &self.own,
        }
    }

    /// A step at `now`, in letters.
    pub fn step(&mut self, now: u64) -> Got {
        let mut fx = core::mem::take(&mut self.fx);
        let f = Facts {
            now,
            voters: &self.voters,
            learners: &self.learners,
            joint: self.joint,
            config_at: self.config_at,
            applied: self.applied,
            commit: self.commit,
            machines: &self.machines,
            words: &self.words,
            home: &self.home,
            own: &self.own,
        };
        let out = self.heal.step(&f, &mut fx);
        let got = self.got(out, &fx);
        self.fx = fx;
        got
    }

    /// A tick at `now`, in letters.
    pub fn tick(&mut self, now: u64) -> Got {
        let mut fx = core::mem::take(&mut self.fx);
        let f = Facts {
            now,
            voters: &self.voters,
            learners: &self.learners,
            joint: self.joint,
            config_at: self.config_at,
            applied: self.applied,
            commit: self.commit,
            machines: &self.machines,
            words: &self.words,
            home: &self.home,
            own: &self.own,
        };
        let out = self.heal.tick(&f, &mut fx);
        let got = self.got(out, &fx);
        self.fx = fx;
        got
    }

    fn got(&self, out: Option<Out>, fx: &Fx) -> Got {
        match out {
            None if self.heal.at_rest() => Got::Rest,
            None => Got::Wait,
            Some(Out::Place) => Got::Place(letters(&fx.placement)),
            Some(Out::First) => Got::First(letters(&fx.placement)),
            Some(Out::Learner(p)) => Got::Learner(letter(p)),
            Some(Out::Promote(p)) => Got::Promote(letter(p)),
            Some(Out::Grow([p, q])) => Got::Grow(letter(p), letter(q)),
            Some(Out::Demote(p)) => Got::Demote(letter(p)),
            Some(Out::Remove(p)) => Got::Remove(letter(p)),
            Some(Out::Update { at }) => Got::Update(at),
            Some(Out::Dial(n)) => Got::Dial(self.machines.get(n).map_or(u8::MAX, |m| letter(m.peer))),
            Some(Out::Transfer { to, hand_back }) => Got::Transfer(letter(to), hand_back),
            Some(Out::Hint(p)) => Got::Hint(letter(p)),
        }
    }

    /// Machine `l`'s link came up at `now`: a `HELLO` on link `link`.
    pub fn up(&mut self, l: u8, link: u32, now: u64) {
        let mut mfx = members::Fx::new();
        self.machines.up(link, who(l), now, &mut mfx).expect("a HELLO taken");
    }

    /// The table's tick at `now`.
    pub fn machines_tick(&mut self, now: u64) {
        let mut mfx = members::Fx::new();
        self.machines.tick(now, &mut mfx);
    }

    /// The dial a step asked, done: `Machines::reach` at `now`.
    pub fn reach(&mut self, l: u8, now: u64) {
        let mut mfx = members::Fx::new();
        let n = self.machines.server(peer(l)).expect("a row");
        self.machines.reach(n, now, &mut mfx);
    }

    /// The group applied a placement entry at `index`.
    pub fn place(&mut self, index: u64, ls: &[u8]) {
        self.own.apply(index, &placement(&peers(ls))).expect("a placement record");
        self.applied = self.applied.max(index);
        self.commit = self.commit.max(index);
    }

    /// The group applied a config entry at `index`.
    pub fn config(&mut self, index: u64, voters: &[u8], learners: &[u8]) {
        self.voters = peers(voters);
        self.learners = peers(learners);
        self.config_at = index;
        self.applied = self.applied.max(index);
        self.commit = self.commit.max(index);
    }
}

/// One step of the world, in letters.
pub fn step(w: &W) -> Got {
    w.build().step(NOW)
}

/// A row's check: the world's step gives `want`.
pub fn expect(w: &W, want: Got) -> Result<(), String> {
    same("the step", step(w), want)
}

/// HEAL 2.5's step, with 2.6's transfer and lead hint's record, read from
/// the page's words alone: what a fresh `Heal` must give on the world `w`
/// at [`NOW`].
#[allow(clippy::too_many_lines)]
pub fn model(w: &W) -> Got {
    let me = w.me;
    let v = &w.voters;
    let l = &w.learners;
    let p = &w.placement;
    let member = |x: u8| v.contains(&x) || l.contains(&x);
    let hinted = |x: u8| w.gone_hints.contains(&x);
    let linked = |x: u8| matches!(w.m(x).st, St::Up(_));
    let gone = |x: u8| x != me && (matches!(w.m(x).st, St::Gone | St::GoneListed) || (hinted(x) && !linked(x)));
    // Listed by a directory within `evict.after`: all but the gone ones no
    // listing named since the first tick.
    let lately = |x: u8| w.m(x).st != St::Gone;
    let retiring = |x: u8| x != me && w.m(x).says & RETIRING != 0;
    let full = |x: u8| x != me && w.m(x).says & FULL != 0;
    let reached = |x: u8| {
        x == me
            || match w.m(x).st {
                St::Up(age) | St::Down(age) => age <= EVICT,
                _ => false,
            }
    };
    let code = |x: u8| x == me || w.m(x).code;
    let answer = |x: u8| w.answers.get(&x).copied().unwrap_or((w.commit, Some(0)));
    let now_answers = |x: u8| x == me || (answer(x).1.is_some_and(|age| age <= ANSWER) && !full(x));
    let ready = |x: u8| x == me || (now_answers(x) && answer(x).0 >= w.commit);
    // HEAL 2.6: a transfer's target is a voter other than the leader, that
    // says neither draining nor retiring, whose last answer did not say it
    // is stalled, and that holds the commit index and answers now.
    let draining = |x: u8| x != me && w.m(x).says & DRAINING != 0;
    let target =
        |x: u8| x != me && v.contains(&x) && !draining(x) && !retiring(x) && !w.stalled.contains(&x) && ready(x);
    let named = |x: u8| w.prefers() == Some(x);
    // A hint naming this server is done once the table names it; one
    // naming a machine in neither the config nor the stored placement, or
    // one gone, is dropped.
    let hint = w.lead_hint.filter(|&h| !(h == me && named(h))).filter(|&h| (member(h) || p.contains(&h)) && !gone(h));
    let mut known = w.others();
    known.push(me);
    known.sort_unstable();
    // The quietest first: one a listing named before one none named (this
    // server's own, here), then the fewest copies, the most room, the
    // lower peer.
    let rank = |x: u8| {
        let m = w.m(x);
        if x == me || !m.named() {
            (u64::MAX, u8::MAX, x)
        } else {
            (m.copies, u8::MAX - m.room, x)
        }
    };
    let pick = |placed: &[u8]| {
        known
            .iter()
            .copied()
            .filter(|&x| !placed.contains(&x) && !gone(x) && reached(x) && !retiring(x) && !full(x) && code(x))
            .min_by_key(|&x| rank(x))
    };
    let dial = |placed: &[u8]| {
        known
            .iter()
            .copied()
            .filter(|&x| {
                x != me
                    && !placed.contains(&x)
                    && !linked(x)
                    && w.m(x).dialable()
                    && !hinted(x)
                    && !retiring(x)
                    && !full(x)
                    && code(x)
                    && !reached(x)
            })
            .min_by_key(|&x| (w.m(x).dialled.map_or(0, |age| NOW - age + 1), rank(x)))
    };
    // The resource's machines: the members, and each other machine not
    // retiring, able to run the code, and not gone or listed lately.
    let counted = |x: u8| member(x) || (!retiring(x) && code(x) && (!gone(x) || lately(x)));
    let count = u64::try_from(known.iter().filter(|&&x| counted(x)).count()).unwrap();
    let live = u64::try_from(known.iter().filter(|&&x| counted(x) && !gone(x)).count()).unwrap();
    // A machine counted only by its listing: time alone takes it out.
    let timed = known.iter().any(|&x| counted(x) && !member(x) && gone(x));
    // A joint config is in flight until Raft's leave of it is applied.
    let busy = w.busy.is_some_and(|b| w.applied < b) || w.joint;
    let mut wait = busy;
    if !busy {
        if let Some(h) = &w.place_hint {
            if h != p {
                return Got::Place(h.clone());
            }
        }
        if let Some(r) = &w.record {
            if r.placement.len() > p.len() {
                return Got::Place(r.placement.clone());
            }
        }
        // A placed machine that is gone, retiring, or outside the config
        // and unable to run the code gives its place to a pick.
        if let Some(k) = p.iter().position(|&x| x != me && (gone(x) || retiring(x) || (!member(x) && !code(x)))) {
            if let Some(q) = pick(p) {
                let mut new = p.clone();
                new[k] = q;
                return Got::Place(new);
            }
            if let Some(d) = dial(p) {
                return Got::Dial(d);
            }
        }
        if p.len() < 3 && w.record.is_some() {
            // Keeping its order, then the voters it leaves out that do
            // not say retiring, then picks, then a retiring voter while no
            // pick stands in for it.
            let mut new = p.clone();
            for &x in v {
                if !new.contains(&x) && !retiring(x) {
                    new.push(x);
                }
            }
            while new.len() < 3 {
                match pick(&new) {
                    Some(q) => new.push(q),
                    None => break,
                }
            }
            for &x in v {
                if new.len() < 3 && !new.contains(&x) {
                    new.push(x);
                }
            }
            if new.len() > p.len() {
                match &w.record {
                    None => {}
                    Some(r) if !r.placed => {
                        if new.len() > r.placement.len() {
                            return Got::First(new);
                        }
                    }
                    Some(_) => return Got::Place(new),
                }
            } else if let Some(d) = dial(p) {
                return Got::Dial(d);
            }
        }
        if v.len() == 4 {
            if let Some(&x) = v.iter().find(|&&x| x != me && gone(x)) {
                return Got::Remove(x);
            }
            for &x in v.iter().filter(|&&x| x != me && !p.contains(&x)) {
                if v.iter().filter(|&&y| y != x).all(|&y| ready(y)) {
                    return Got::Remove(x);
                }
                wait = true;
            }
        }
        if let Some(&x) = l.iter().find(|&&x| gone(x)) {
            return Got::Remove(x);
        }
        if let Some(&x) = l.iter().find(|&&x| !p.contains(&x)) {
            return Got::Remove(x);
        }
        // Three live machines settle both rules, whatever time does.
        if v.len() <= 2 && timed && live < 3 {
            wait = true;
        }
        if v.len() == 2 && live < 3 && count > 2 && !retiring(v[0]) && !retiring(v[1]) && v.contains(&me) {
            // The voter that is not the leader, only while it answers now.
            let other = if v[0] == me { v[1] } else { v[0] };
            if now_answers(other) {
                return Got::Demote(other);
            }
        }
        if v.len() <= 3 {
            let placed_learners: Vec<u8> =
                p.iter().copied().filter(|&x| l.contains(&x) && !v.contains(&x) && !retiring(x)).collect();
            let unready = placed_learners.iter().any(|&x| !ready(x));
            let first = placed_learners.iter().copied().find(|&x| ready(x));
            if v.len() >= 2 {
                if let Some(x) = first {
                    return Got::Promote(x);
                }
                if unready {
                    wait = true;
                }
            } else {
                // From one voter: every placed machine but the voter that is
                // not gone is a learner, not retiring; the first two at
                // once, one joint change, while none placed is gone, or one
                // alone at two machines.
                let others: Vec<u8> = p.iter().copied().filter(|x| !v.contains(x)).collect();
                let held = others.iter().any(|&x| if member(x) { retiring(x) } else { !gone(x) });
                let passed = others.iter().any(|&x| !member(x) && gone(x));
                let together = p.len() >= 3 && !passed;
                if !held && (together || count <= 2) {
                    if let ([x, y, ..], true, false) = (&placed_learners[..], together, unready) {
                        return Got::Grow(*x, *y);
                    }
                    if let (Some(x), false) = (first, unready) {
                        return Got::Promote(x);
                    }
                    if unready {
                        wait = true;
                    }
                }
            }
        }
        for &x in p.iter().filter(|&&x| !member(x)) {
            if gone(x) || retiring(x) || full(x) || !code(x) {
                continue;
            }
            if reached(x) {
                return Got::Learner(x);
            }
            if !linked(x) && w.m(x).dialable() && !hinted(x) {
                return Got::Dial(x);
            }
        }
        // After item 7: a lead hint's transfer, once the table names its
        // machine; else, with no hint kept, a hand-back ask kept less than
        // half of `won`, from the member the table names preferred.
        match (hint, w.ask) {
            (Some(h), _) if named(h) && target(h) => return Got::Transfer(h, false),
            (None, Some((p, age))) if age < WON / 2 && named(p) && target(p) => return Got::Transfer(p, true),
            // An ask whose asker could take it but for being behind the
            // commit or not answering now is kept and waited on.
            (None, Some((p, age)))
                if age < WON / 2
                    && named(p)
                    && p != me
                    && v.contains(&p)
                    && !draining(p)
                    && !retiring(p)
                    && !full(p)
                    && !w.stalled.contains(&p) =>
            {
                wait = true;
            }
            _ => {}
        }
    }
    if let Some(r) = &w.record {
        let differs = r.voters != *v || r.learners != *l || (r.placement != *p && p.len() >= r.placement.len());
        let at = w.config_at.max(if p.is_empty() { 0 } else { w.placed_at });
        if differs && at > r.at {
            return Got::Update(at);
        }
        // Beside item 8: a lead hint's record, while the table does not
        // name its machine.
        if let Some(h) = hint.filter(|&h| !named(h)) {
            return Got::Hint(h);
        }
    }
    // A hint kept, or an ask kept while a change is in flight, is waited on.
    if hint.is_some() || (busy && w.ask.is_some()) {
        wait = true;
    }
    if wait {
        Got::Wait
    } else {
        Got::Rest
    }
}

impl Draw {
    /// Some of `pool`, `at_least` or more and at most `most`, in a drawn
    /// order, none twice.
    pub fn some(&mut self, pool: &[u8], at_least: u64, most: u64) -> Vec<u8> {
        let mut pool = pool.to_vec();
        let most = most.min(u64::try_from(pool.len()).unwrap());
        let n = at_least.min(most) + self.below(most - at_least.min(most) + 1);
        let mut out = Vec::new();
        for _ in 0..n {
            let k = usize::try_from(self.below(u64::try_from(pool.len()).unwrap())).unwrap();
            out.push(pool.remove(k));
        }
        out
    }

    /// A drawn world: two to eight machines in drawn states, a config, a
    /// placement and a record drawn among them, answers, a change in flight
    /// and hints, each now and then. One world in three is calm: every
    /// machine live, the placement the voters', the record the config's,
    /// no hint and nothing in flight, so that many are at rest.
    pub fn world(&mut self) -> W {
        let calm = self.one_in(3);
        let me = u8::try_from(self.below(u64::from(LETTERS))).unwrap();
        let mut all: Vec<u8> = self.some(&(0..LETTERS).collect::<Vec<u8>>(), 2, 7);
        if !all.contains(&me) {
            all.push(me);
        }
        let others: Vec<u8> = all.iter().copied().filter(|&l| l != me).collect();
        let mut voters = self.some(&others, 0, 3);
        voters.push(me);
        voters.sort_unstable();
        let rest: Vec<u8> = others.iter().copied().filter(|l| !voters.contains(l)).collect();
        let mut learners = self.some(&rest, 0, 2);
        learners.sort_unstable();
        let mut placement = self.some(&all, 0, 4);
        if self.below(3) > 0 && !placement.contains(&me) && !placement.is_empty() {
            placement[0] = me;
        }
        if calm {
            placement.clone_from(&voters);
            placement.extend(&learners);
        }
        let config_at = 1 + self.below(10);
        let placed_at = if placement.is_empty() { 0 } else { 1 + self.below(10) };
        let applied = config_at.max(placed_at) + self.below(5);
        let commit = applied + self.below(3);
        let mut machines = BTreeMap::new();
        for &l in &others {
            let age = [0, 50, ANSWER + 100, EVICT / 2][usize::try_from(self.below(4)).unwrap()];
            let st = match self.below(7) {
                _ if calm => St::Up(age.min(50)),
                0 => St::Listed,
                1 => St::Gone,
                2 => St::Down(age),
                3 => St::GoneListed,
                _ => St::Up(age),
            };
            let says = match (st, self.below(8)) {
                _ if calm => 0,
                (St::Up(_) | St::Down(_), 0) => RETIRING,
                (St::Up(_) | St::Down(_), 1) => FULL,
                _ => 0,
            };
            let room = u8::try_from(self.below(4) * 80).unwrap();
            let dialled =
                if self.one_in(6) { Some([10, AGAIN + 10][usize::try_from(self.below(2)).unwrap()]) } else { None };
            let listed = !self.one_in(8);
            let m = M {
                st,
                says,
                copies: self.below(6),
                room,
                code: !self.one_in(7),
                address: !self.one_in(5),
                dialled,
                listed,
            };
            machines.insert(l, m);
        }
        let mut answers = BTreeMap::new();
        for &l in voters.iter().chain(&learners).filter(|&&l| l != me) {
            if self.one_in(3) {
                let matched = commit.saturating_sub(self.below(2));
                let age = [None, Some(0), Some(ANSWER + 1)][usize::try_from(self.below(3)).unwrap()];
                answers.insert(l, (matched, age));
            }
        }
        let record = match self.below(10) {
            0 => None,
            1..=4 => {
                let first = all[usize::try_from(self.below(u64::try_from(all.len()).unwrap())).unwrap()];
                let mut p = self.some(&all, 0, 2);
                p.retain(|&l| l != first);
                p.insert(0, first);
                p.truncate(2);
                Some(founded(&[first], &p))
            }
            _ => {
                let mut rv = self.some(&all, 1, 3);
                rv.sort_unstable();
                let pool: Vec<u8> = all.iter().copied().filter(|l| !rv.contains(l)).collect();
                let mut rl = self.some(&pool, 0, 1);
                rl.sort_unstable();
                let rp = self.some(&all, 2, 4);
                if self.one_in(2) {
                    Some(updated(&voters, &learners, &rp, 1 + self.below(config_at.max(placed_at) + 3)))
                } else {
                    Some(updated(&rv, &rl, &rp, 1 + self.below(config_at.max(placed_at) + 3)))
                }
            }
        };
        let record = record.filter(|r| !r.placed || r.placement.len() >= 2);
        let record = if calm && placement.len() >= 2 {
            Some(updated(&voters, &learners, &placement, config_at.max(placed_at)))
        } else {
            record
        };
        let busy = match self.below(5) {
            _ if calm => None,
            0 => Some(applied + 1),
            1 => Some(applied),
            _ => None,
        };
        let gone_hints = if !calm && self.one_in(6) { self.some(&others, 1, 1) } else { Vec::new() };
        let place_hint = if !calm && self.one_in(10) { Some(self.some(&all, 1, 4)) } else { None };
        // A joint config, now and then: growth's joint change applied,
        // Raft's leave of it not yet.
        let joint = !calm && self.one_in(8);
        W {
            me,
            hosts: false,
            groups: if record.is_some() { 1 + u16::try_from(self.below(2)).unwrap() } else { 1 },
            voters,
            learners,
            joint,
            placement,
            record,
            machines,
            answers,
            config_at,
            placed_at,
            applied,
            commit,
            busy,
            gone_hints,
            place_hint,
            preferred: None,
            ask: None,
            lead_hint: None,
            stalled: Vec::new(),
        }
    }

    /// A drawn world with the hand-back's facts too (HEAL 2.6): now and
    /// then a lead hint's record naming a drawn machine preferred, a
    /// hand-back ask, most often from the preferred member, of a drawn
    /// age, a lead hint, followers whose answers say stalled, and machines
    /// that say draining.
    pub fn back_world(&mut self) -> W {
        let mut w = self.world();
        let mut all = w.others();
        all.push(w.me);
        all.sort_unstable();
        let pick =
            |d: &mut Draw, from: &[u8]| from[usize::try_from(d.below(u64::try_from(from.len()).unwrap())).unwrap()];
        if w.record.is_some() && self.one_in(3) {
            w.preferred = Some(pick(self, &all));
        }
        if self.below(3) > 0 {
            let asker = match w.prefers() {
                Some(p) if p != w.me && self.below(3) > 0 => p,
                _ => pick(self, &all),
            };
            let age = [0, 10, WON / 2 - 1, WON / 2, WON - 1][usize::try_from(self.below(5)).unwrap()];
            w.ask = Some((asker, age));
        }
        if self.one_in(4) {
            // Most often a voter, and then half the time one the table
            // already names, so that the hint's transfer comes up.
            let voters: Vec<u8> = w.voters.iter().copied().filter(|&l| l != w.me).collect();
            let h = if voters.is_empty() || self.one_in(3) { pick(self, &all) } else { pick(self, &voters) };
            w.lead_hint = Some(h);
            if w.record.is_some() && self.one_in(2) {
                w.preferred = Some(h);
            }
        }
        for &l in w.voters.iter().chain(&w.learners) {
            if l != w.me && self.one_in(6) {
                w.stalled.push(l);
            }
        }
        for l in all.iter().copied().filter(|&l| l != w.me) {
            if matches!(w.m(l).st, St::Up(_) | St::Down(_)) && self.one_in(8) {
                let m = w.m(l);
                w.machines.insert(l, M { says: m.says | DRAINING, ..m });
            }
        }
        w
    }
}
