//! One member's threads and its front (HEAL 2.6, "The preferred member's
//! ask" and "The front's count"), run through drawn hand-offs and frames,
//! as the elections model ran them (models/heal-elect): each group's copy
//! a `Pull` on its thread, the front's `Cap`, hand-offs between them that
//! are never lost but may wait (in order for one group), and frames on the
//! wire to and from each group's leader elsewhere that may be lost, late
//! or doubled. The leaders take every `TRANSFER` and answer it with a
//! hand-back's `TIMEOUT-NOW`: the worst a leader may do, so the member's
//! half is held alone. A crash loses the life's state and its hand-offs,
//! never the frames already on the wire.
//!
//! The properties, after each input, read from what this check fed and
//! saw, never from the model's choice:
//! 1. the front holds at most the cap's places (`CapHeld`, `handback.3`);
//! 2. the front's count is the places on their way to a thread, those
//!    held, and those on their way back (`CountRight`), every return finds
//!    its place, and the front's waiting asks are the asks it took and has
//!    neither granted nor had withdrawn: a closed copy's withdraw takes its
//!    ask away while it waits, and changes nothing once it was granted;
//! 3. a hand-back's `TIMEOUT-NOW` is taken only by a copy that holds a
//!    place (`PullsUnderCap`: the elections model's second fix);
//! 4. no `TIMEOUT-NOW` is taken while this server says draining or
//!    retiring (the model's first fix) or is stalled (`watchdog.2`);
//! 5. each grant goes to the busiest waiting ask, the earliest of equals
//!    (`handback.3`), by its rank fixed when the front took it, so an old
//!    ask whose count has halved since ranks as that count;
//! 6. an ask only once the copy's facts said it wants the leadership at
//!    every step for `settle.ms`, from its last return (`handback.1`), and a
//!    `TRANSFER` only from a copy that was waiting for its grant and wants
//!    the leadership, to the leader it knows: the preferred member, a voter
//!    (`handback.2`), caught up, neither leaving (`planner-hints.6`) nor
//!    stalled;
//! 7. a copy's `due` is never while it is idle or waits, `since` plus
//!    `settle.ms` while it settles and `since` plus `won` while it holds a
//!    place;
//! 8. once time passes and Node steps each copy whose due it reached, no
//!    copy holds a place it took `won` or more before (`handback.4`).

use alloc::collections::BTreeMap;

use kernel::heal::{Cap, Key, Pull, PullFacts, PullOut, PullState};

use super::{Draw, NOW, SETTLE, WON};

/// The cap of the whole hand-back of ten groups, and the peer ids: this
/// member, the groups' leader and a third machine.
const CAP: u32 = 4;
const ME: u64 = 11;
const LEADER: u64 = 22;
const THIRD: u64 = 33;

/// One group's copy on this member.
struct Copy {
    key: Key,
    pull: Pull,
    open: bool,
    voter: bool,
    preferred: bool,
    leader: u64,
    applied: u64,
    commit: u64,
    /// The check's own reading: since when the copy's facts said it wants
    /// the leadership at every step, from its last return.
    wanted: Option<u64>,
}

/// A hand-off on its way to the front.
#[derive(Clone, Copy, Debug)]
enum Hand {
    Ask(Key, u64),
    Return(Key),
    Withdraw(Key),
}

/// A frame on the wire.
#[derive(Clone, Copy, Debug)]
enum Frame {
    /// A `TRANSFER` to the group's leader.
    Transfer(Key),
    /// A `TIMEOUT-NOW` to this member's copy, with the hand-back bit.
    TimeoutNow(Key, bool),
}

/// The member and what is on its way.
struct World {
    now: u64,
    /// The cap: drawn small in some worlds, so that asks wait together.
    most: u32,
    leaving: bool,
    stalled: bool,
    cap: Cap,
    copies: Vec<Copy>,
    front: Vec<Hand>,
    grants: Vec<Key>,
    wire: Vec<Frame>,
    /// The asks the front took and has not granted, as this check saw
    /// them: the key, the rank and their order.
    waiting: Vec<(Key, u64, u64)>,
    order: u64,
    /// The grants given, in order.
    granted: Vec<Key>,
    seen: BTreeMap<&'static str, u64>,
    trail: Vec<String>,
}

/// An ask's rank at the front, by the page's words ("Busiest first, as
/// time passes"): 0 for no writes, else the time it is taken, plus 1, plus
/// the log of the writes, base 2, in 1,024ths, 1,024 k for a top bit k
/// plus the ten bits after it.
fn rank(writes: u64, now: u64) -> u64 {
    if writes == 0 {
        return 0;
    }
    let k = 63 - writes.leading_zeros();
    // The writes over 2^k, in 1,024ths: from 1,024 up to 2,047.
    let scaled = (u128::from(writes) << 10) >> k;
    now + 1 + 1_024 * u64::from(k) + u64::try_from(scaled - 1_024).unwrap()
}

/// Whether a copy with facts `f` wants the leadership, by the page's
/// words.
fn wants(f: &PullFacts) -> bool {
    f.preferred == f.me
        && f.voter
        && f.leader != f.me
        && f.leader != 0
        && f.applied >= f.commit
        && !f.leaving
        && !f.stalled
}

impl World {
    fn new(most: u32, copies: Vec<Copy>) -> World {
        World {
            now: NOW,
            most,
            leaving: false,
            stalled: false,
            cap: Cap::new(most),
            copies,
            front: Vec::new(),
            grants: Vec::new(),
            wire: Vec::new(),
            waiting: Vec::new(),
            order: 0,
            granted: Vec::new(),
            seen: BTreeMap::new(),
            trail: Vec::new(),
        }
    }

    fn saw(&mut self, what: &'static str) {
        *self.seen.entry(what).or_default() += 1;
    }

    fn facts(&self, i: usize) -> PullFacts {
        let c = &self.copies[i];
        PullFacts {
            now: self.now,
            me: ME,
            preferred: if c.preferred { ME } else { THIRD },
            voter: c.voter,
            leader: c.leader,
            applied: c.applied,
            commit: c.commit,
            leaving: self.leaving,
            stalled: self.stalled,
        }
    }

    fn copy_of(&self, key: Key) -> Option<usize> {
        self.copies.iter().position(|c| c.key == key)
    }

    /// Time passes `by` ms, and Node steps each open copy whose due it
    /// reaches.
    fn pass(&mut self, by: u64) -> Result<(), String> {
        self.now += by;
        self.trail.push(format!("time to {}", self.now - NOW));
        for k in 0..self.copies.len() {
            if self.copies[k].open && self.copies[k].pull.due() <= self.now {
                self.step(k)?;
            }
        }
        for c in self.copies.iter().filter(|c| c.open) {
            if let PullState::Holding { since } = c.pull.state() {
                if since + WON <= self.now {
                    return Err(format!("8: {:?} holds its place from {} past won", c.key, since - NOW));
                }
            }
        }
        Ok(())
    }

    /// Node's step of copy `i`, at a fact it reads or at its due.
    fn step(&mut self, i: usize) -> Result<(), String> {
        if !self.copies[i].open {
            return Ok(());
        }
        let f = self.facts(i);
        let want = wants(&f);
        let out = self.copies[i].pull.step(&f);
        let now = self.now;
        let c = &mut self.copies[i];
        if !want {
            c.wanted = None;
        } else if c.wanted.is_none() {
            c.wanted = Some(now);
        }
        let key = c.key;
        match out {
            Some(PullOut::Ask { writes }) => {
                if !c.wanted.is_some_and(|t| now >= t + SETTLE) {
                    return Err(format!("6: {key:?} asked, wanting since {:?}", c.wanted));
                }
                self.front.push(Hand::Ask(key, writes));
                self.trail.push(format!("{} asks, {writes}", key.group));
                self.saw("ask");
            }
            Some(PullOut::Return) => {
                c.wanted = if want { Some(now) } else { None };
                self.front.push(Hand::Return(key));
                self.trail.push(format!("{} gives back", key.group));
                self.saw("give back");
            }
            Some(out @ (PullOut::Transfer { .. } | PullOut::Withdraw)) => {
                return Err(format!("{key:?}: a step gave {out:?}"));
            }
            None => {}
        }
        Ok(())
    }

    /// A hand-off reaches the front: the first on its way for a drawn
    /// group. Then every grant the count gives.
    fn front(&mut self, d: &mut Draw) -> Result<(), String> {
        if self.front.is_empty() {
            return Ok(());
        }
        let k = usize::try_from(d.below(u64::try_from(self.front.len()).unwrap())).unwrap();
        self.front_at(k)
    }

    /// The first hand-off on its way to the front for the group of the
    /// `k`-th reaches it.
    fn front_at(&mut self, k: usize) -> Result<(), String> {
        let pick = match self.front[k] {
            Hand::Ask(k, _) | Hand::Return(k) | Hand::Withdraw(k) => k,
        };
        let at = self
            .front
            .iter()
            .position(|h| matches!(*h, Hand::Ask(k, _) | Hand::Return(k) | Hand::Withdraw(k) if k == pick))
            .unwrap();
        match self.front.remove(at) {
            Hand::Ask(key, writes) => {
                self.waiting.push((key, rank(writes, self.now), self.order));
                self.order += 1;
                self.cap.ask(key, writes, self.now);
                self.trail.push(format!("front takes {}'s ask", key.group));
            }
            Hand::Return(key) => {
                if !self.cap.returned(key) {
                    return Err(format!("2: {key:?}'s return found no place"));
                }
                self.trail.push(format!("front takes {}'s return", key.group));
            }
            Hand::Withdraw(key) => {
                // The ask it withdraws waits still, or was granted first.
                let had = self.waiting.iter().position(|w| w.0 == key);
                if let Some(at) = had {
                    self.waiting.remove(at);
                    self.saw("withdrawn");
                }
                if self.cap.withdrawn(key) != had.is_some() {
                    return Err(format!("2: {key:?}'s withdraw, an ask waiting {}", had.is_some()));
                }
                self.trail.push(format!("front takes {}'s withdraw", key.group));
            }
        }
        self.grant()
    }

    /// Every grant the count gives now.
    fn grant(&mut self) -> Result<(), String> {
        while let Some(key) = self.cap.grant() {
            let best = self.waiting.iter().enumerate().max_by_key(|(_, &(_, w, o))| (w, u64::MAX - o)).map(|(k, _)| k);
            let Some(best) = best else { return Err(format!("{key:?} granted with no ask waiting")) };
            if self.waiting[best].0 != key {
                return Err(format!("5: {key:?} granted, the busiest waiting {:?}", self.waiting[best]));
            }
            self.waiting.remove(best);
            self.grants.push(key);
            self.granted.push(key);
            self.trail.push(format!("front grants {}", key.group));
            self.saw("grant");
        }
        if !self.waiting.is_empty() {
            self.saw("cap full");
        }
        Ok(())
    }

    /// A grant reaches its group's thread: the first on its way for a
    /// drawn group.
    fn deliver_grant(&mut self, d: &mut Draw) -> Result<(), String> {
        if self.grants.is_empty() {
            return Ok(());
        }
        let k = usize::try_from(d.below(u64::try_from(self.grants.len()).unwrap())).unwrap();
        let key = self.grants[k];
        self.grant_at(k)?;
        // A second grant for the group, of an ask made twice, may come
        // just after the first.
        match self.grants.iter().position(|&g| g == key) {
            Some(k) if d.one_in(2) => self.grant_at(k),
            _ => Ok(()),
        }
    }

    /// The `k`-th grant on its way reaches its group's thread.
    fn grant_at(&mut self, k: usize) -> Result<(), String> {
        let key = self.grants.remove(k);
        let Some(i) = self.copy_of(key).filter(|&i| self.copies[i].open) else {
            // No copy: the thread gives the place back at once.
            self.front.push(Hand::Return(key));
            self.trail.push(format!("{} has no copy for its grant", key.group));
            return Ok(());
        };
        let f = self.facts(i);
        let want = wants(&f);
        let was = self.copies[i].pull.state();
        if was != PullState::Waiting {
            self.saw("grant to a copy that does not wait");
        }
        if matches!(was, PullState::Holding { .. }) {
            self.saw("grant to a copy that holds");
        }
        match self.copies[i].pull.granted(&f) {
            PullOut::Transfer { to } => {
                if was != PullState::Waiting {
                    return Err(format!("6: {key:?} sent TRANSFER at a grant, its ask {was:?}"));
                }
                if !want || to != f.leader {
                    return Err(format!("6: {key:?} sent TRANSFER to {to} with facts {f:?}"));
                }
                self.wire.push(Frame::Transfer(key));
                self.trail.push(format!("{} sends TRANSFER", key.group));
                self.saw("transfer sent");
            }
            PullOut::Return => {
                if !want {
                    self.copies[i].wanted = None;
                }
                self.front.push(Hand::Return(key));
                self.trail.push(format!("{} gives its grant back", key.group));
            }
            out @ (PullOut::Ask { .. } | PullOut::Withdraw) => return Err(format!("{key:?}: a grant gave {out:?}")),
        }
        Ok(())
    }

    /// A frame reaches its end, or is lost, or reaches it and stays on
    /// the wire to come again.
    fn wire(&mut self, d: &mut Draw) -> Result<(), String> {
        if self.wire.is_empty() {
            return Ok(());
        }
        let at = usize::try_from(d.below(u64::try_from(self.wire.len()).unwrap())).unwrap();
        let frame = self.wire[at];
        match d.below(6) {
            0 => {
                self.wire.remove(at);
                self.trail.push(format!("{frame:?} lost"));
                return Ok(());
            }
            1 => self.trail.push(format!("{frame:?} doubled")),
            _ => {
                self.wire.remove(at);
            }
        }
        match frame {
            Frame::Transfer(key) => {
                // The leader takes every ask, while it still leads.
                if self.copy_of(key).is_some_and(|i| self.copies[i].leader != ME) {
                    self.wire.push(Frame::TimeoutNow(key, true));
                    self.trail.push(format!("{}'s leader sends TIMEOUT-NOW", key.group));
                }
            }
            Frame::TimeoutNow(key, bit) => self.timeout_now(key, bit)?,
        }
        Ok(())
    }

    /// A `TIMEOUT-NOW` reaches this member's copy of `key`'s group.
    fn timeout_now(&mut self, key: Key, bit: bool) -> Result<(), String> {
        let Some(i) = self.copy_of(key).filter(|&i| self.copies[i].open && self.copies[i].voter) else {
            return Ok(());
        };
        let held = matches!(self.copies[i].pull.state(), PullState::Holding { .. });
        if !self.copies[i].pull.takes(bit, self.leaving, self.stalled) {
            self.trail.push(format!("{} drops TIMEOUT-NOW, bit {bit}", key.group));
            if self.leaving || self.stalled {
                self.saw("dropped leaving or stalled");
            } else {
                self.saw("dropped with no place");
            }
            return Ok(());
        }
        if bit && !held {
            return Err(format!("3: {key:?} took a hand-back's TIMEOUT-NOW holding no place"));
        }
        if self.leaving || self.stalled {
            return Err(format!("4: {key:?} took TIMEOUT-NOW, leaving {}, stalled {}", self.leaving, self.stalled));
        }
        self.copies[i].leader = ME;
        self.trail.push(format!("{} wins, bit {bit}", key.group));
        self.saw(if bit { "won by a hand-back" } else { "won" });
        self.step(i)
    }

    /// Properties 1 and 2.
    fn check(&self) -> Result<(), String> {
        let held = self.cap.held();
        if held > self.most {
            return Err(format!("1: the front holds {held} places"));
        }
        let holding =
            self.copies.iter().filter(|c| c.open && matches!(c.pull.state(), PullState::Holding { .. })).count();
        let returns = self.front.iter().filter(|h| matches!(h, Hand::Return(_))).count();
        let count = u32::try_from(self.grants.len() + holding + returns).unwrap();
        if held != count {
            return Err(format!(
                "2: the front holds {held}, granted on their way {}, held {holding}, returns on their way {returns}",
                self.grants.len()
            ));
        }
        let waiting = u32::try_from(self.waiting.len()).unwrap();
        if self.cap.waiting() != waiting {
            return Err(format!("2: the front has {} asks waiting, not {waiting}", self.cap.waiting()));
        }
        for c in self.copies.iter().filter(|c| c.open) {
            let due = match c.pull.state() {
                PullState::Idle | PullState::Waiting => u64::MAX,
                PullState::Settling { since } => since + SETTLE,
                PullState::Holding { since } => since + WON,
            };
            if c.pull.due() != due {
                return Err(format!("7: {:?} due at {}, its ask {:?}", c.key, c.pull.due(), c.pull.state()));
            }
        }
        Ok(())
    }

    /// One drawn input.
    #[allow(clippy::too_many_lines)]
    fn input(&mut self, d: &mut Draw) -> Result<(), String> {
        let n = u64::try_from(self.copies.len()).unwrap();
        let i = usize::try_from(d.below(n)).unwrap();
        match d.below(24) {
            0..=2 => self.front(d)?,
            3 | 4 => self.deliver_grant(d)?,
            5..=7 => self.wire(d)?,
            8..=10 => self.pass([1, 500, WON / 2, WON, SETTLE / 2, SETTLE][usize::try_from(d.below(6)).unwrap()])?,
            11 => self.step(i)?,
            12 | 13 => {
                // A few writes, or a burst; at times just before a settling
                // copy asks, so that an old busy ask and a newer one may
                // wait together.
                let n = if d.one_in(2) { 1 + d.below(200) } else { 1 << d.below(24) };
                let due = self.copies[i].pull.due();
                let settling =
                    matches!(self.copies[i].pull.state(), PullState::Settling { .. }) && due > self.now && d.one_in(2);
                if settling {
                    let lead = 1 + d.below((due - self.now).min(3_000));
                    self.pass(due - self.now - lead)?;
                }
                let at = self.now;
                self.copies[i].pull.wrote(n, at);
                if settling {
                    self.pass(due.saturating_sub(self.now))?;
                }
            }
            14 => {
                // The group's leader moves: another machine wins, or none
                // is known for a while.
                let c = &mut self.copies[i];
                c.leader = [LEADER, THIRD, 0, LEADER][usize::try_from(d.below(4)).unwrap()];
                self.trail.push(format!("{} led by {}", c.key.group, c.leader));
                self.step(i)?;
            }
            15 => {
                let c = &mut self.copies[i];
                if c.applied < c.commit {
                    c.applied = c.commit;
                } else {
                    c.commit += 1;
                }
                self.step(i)?;
            }
            16 => {
                let c = &mut self.copies[i];
                if d.one_in(3) {
                    c.voter = !c.voter;
                } else {
                    c.preferred = !c.preferred;
                }
                self.trail.push(format!("{} voter {}, preferred {}", c.key.group, c.voter, c.preferred));
                self.step(i)?;
            }
            17 => {
                // This server starts or ends a drain or a retire, or its
                // watchdog's verdict changes: every copy steps.
                if d.one_in(2) {
                    self.leaving = !self.leaving;
                } else {
                    self.stalled = !self.stalled;
                }
                self.trail.push(format!("leaving {}, stalled {}", self.leaving, self.stalled));
                for k in 0..self.copies.len() {
                    self.step(k)?;
                }
            }
            18 => {
                // A hand-over's or a lead hint's TIMEOUT-NOW, with no bit.
                let key = self.copies[i].key;
                self.wire.push(Frame::TimeoutNow(key, false));
            }
            19 => {
                // The copy goes, or comes again.
                let c = &mut self.copies[i];
                if c.open {
                    c.open = false;
                    match c.pull.close() {
                        Some(PullOut::Return) => self.front.push(Hand::Return(c.key)),
                        Some(PullOut::Withdraw) => self.front.push(Hand::Withdraw(c.key)),
                        None => {}
                        Some(out) => return Err(format!("{:?}: a close gave {out:?}", c.key)),
                    }
                    self.trail.push(format!("{} closed", c.key.group));
                    if d.one_in(2) {
                        // Opened again at once, so a grant on its way may
                        // reach the new copy, waiting, settling or holding;
                        // at times it settles at once too, and asks again
                        // while its old grant is still on its way.
                        c.open = true;
                        c.pull = Pull::new(SETTLE, WON);
                        c.wanted = None;
                        self.trail.push(format!("{} opened", c.key.group));
                        self.step(i)?;
                        let due = self.copies[i].pull.due();
                        if due != u64::MAX && d.one_in(2) {
                            self.pass(due - self.now)?;
                        }
                    }
                } else {
                    c.open = true;
                    c.pull = Pull::new(SETTLE, WON);
                    c.wanted = None;
                    self.trail.push(format!("{} opened", c.key.group));
                    self.step(i)?;
                }
            }
            20 if d.one_in(4) => {
                // A crash: the life's state and hand-offs go; the frames
                // on the wire stay.
                self.cap = Cap::new(self.most);
                self.front.clear();
                self.grants.clear();
                self.waiting.clear();
                for c in &mut self.copies {
                    c.pull = Pull::new(SETTLE, WON);
                    c.wanted = None;
                    c.open = true;
                    if c.leader == ME {
                        c.leader = LEADER;
                    }
                }
                self.trail.push("crash".to_string());
                self.saw("crash");
            }
            _ => self.front(d)?,
        }
        self.check()
    }
}

/// A member with copies of `groups` groups, most of them its preferred
/// voters, every group led by [`LEADER`].
fn copies(d: &mut Draw, groups: u64) -> Vec<Copy> {
    (0..groups)
        .map(|g| Copy {
            key: Key { resource: 7 + g % 2, group: u16::try_from(g / 2).unwrap() },
            pull: Pull::new(SETTLE, WON),
            open: true,
            voter: !d.one_in(8),
            preferred: !d.one_in(4),
            leader: LEADER,
            applied: 10,
            commit: 10,
            wanted: None,
        })
        .collect()
}

/// The properties on `worlds` drawn members of each seed, each run
/// through `inputs` drawn inputs. Each kind of event must come up at least
/// `least` times, so that no property holds only because nothing reached
/// it.
pub fn hold(seeds: &[u64], worlds: u32, inputs: u32, least: u64) -> Result<(), String> {
    let mut seen: BTreeMap<&'static str, u64> = BTreeMap::new();
    for &seed in seeds {
        let mut d = Draw(seed);
        for k in 0..worlds {
            let groups = 5 + d.below(5);
            let most = [1, 2, 4, 4][usize::try_from(d.below(4)).unwrap()];
            let mut w = World::new(most, copies(&mut d, groups));
            for i in 0..w.copies.len() {
                w.step(i).map_err(|why| format!("seed {seed}, world {k}, a first step: {why}"))?;
            }
            for i in 0..inputs {
                if let Err(why) = w.input(&mut d) {
                    let last = w.trail.len().saturating_sub(16);
                    return Err(format!(
                        "seed {seed}, world {k}, input {i}: {why}; the last inputs: {}",
                        w.trail[last..].join(", ")
                    ));
                }
            }
            for (k, n) in w.seen {
                *seen.entry(k).or_default() += n;
            }
        }
    }
    let kinds = [
        "ask",
        "grant",
        "cap full",
        "transfer sent",
        "won by a hand-back",
        "won",
        "give back",
        "dropped with no place",
        "dropped leaving or stalled",
        "crash",
        "grant to a copy that does not wait",
        "withdrawn",
    ];
    // A grant reaches a copy that holds a place only when the copy closed,
    // opened again and asked again while its old grant was on its way,
    // and both grants come within `won`: rarer, so a quarter of the bar.
    let rare = [("grant to a copy that holds", least / 4)];
    let bars = kinds.iter().map(|&k| (k, least)).chain(rare);
    match bars.into_iter().find(|&(k, n)| seen.get(k).copied().unwrap_or(0) < n) {
        Some((k, n)) => Err(format!("{k} came up fewer than {n} times: {seen:?}")),
        None => Ok(()),
    }
}

/// Ten groups whose preferred member is this one, none faulted: each
/// settles, asks, and is handed back, at most four at a time, until it
/// leads every one and holds no place. The asks reach the front in group
/// order, so the first four are granted as they come and the six that
/// wait go busiest first.
pub fn ten_groups() -> Result<(), String> {
    let mut d = Draw(1);
    let mut w = World::new(CAP, copies(&mut d, 0));
    w.copies = (0..10u16)
        .map(|g| Copy {
            key: Key { resource: 7, group: g },
            pull: Pull::new(SETTLE, WON),
            open: true,
            voter: true,
            preferred: true,
            leader: LEADER,
            applied: 10,
            commit: 10,
            wanted: None,
        })
        .collect();
    for i in 0..10 {
        w.step(i)?;
    }
    w.now += SETTLE - 1;
    // Group `g` applied `10 (g + 1)` writes just before it asks.
    for (g, c) in (1..).zip(&mut w.copies) {
        c.pull.wrote(10 * g, w.now);
    }
    w.now += 1;
    for i in 0..10 {
        w.step(i)?;
    }
    let mut most = 0;
    for _ in 0..200 {
        // Everything on its way arrives, in order, one kind at a time.
        while !w.front.is_empty() {
            w.front_at(0)?;
            most = most.max(w.cap.held());
            w.check()?;
        }
        while !w.grants.is_empty() {
            w.grant_at(0)?;
            w.check()?;
        }
        while let Some(frame) = w.wire.first().copied() {
            w.wire.remove(0);
            match frame {
                Frame::Transfer(key) => w.wire.push(Frame::TimeoutNow(key, true)),
                Frame::TimeoutNow(key, bit) => w.timeout_now(key, bit)?,
            }
            w.check()?;
        }
        if w.front.is_empty() && w.grants.is_empty() && w.wire.is_empty() {
            break;
        }
    }
    let led = w.copies.iter().filter(|c| c.leader == ME).count();
    let order: Vec<u16> = w.granted.iter().map(|k| k.group).collect();
    super::same("the groups led", led, 10)?;
    super::same("the places held at the end", w.cap.held(), 0)?;
    super::same("the most places held at once", most, CAP)?;
    super::same("the grants' order", order, vec![0, 1, 2, 3, 9, 8, 7, 6, 5, 4])
}
