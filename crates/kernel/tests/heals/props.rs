//! The page's safety properties of growth and healing (HEAL 2.4 and 2.5),
//! checked on drawn worlds and on drawn runs of inputs after each, apart
//! from the plain model: each change a step gives is held to what the page
//! forbids, read from the tables the step reads and from the answers this
//! check fed it, never from the model's choice. So a mistake the model
//! shares, or one only a run of steps shows, is still caught.
//!
//! The properties, at each step and tick of a run:
//! 1. at most one change for the group's log in flight: from a change
//!    given until Raft drops it or the group applies its entry, and at a
//!    gain until the group applies its log's last entry, no other;
//! 2. a voter removed only from four voters, so never from three before
//!    the add is promoted;
//! 3. never the leader removed or made a learner;
//! 4. a learner promoted only while it holds the commit index, as its
//!    answers since this copy's gain said, answers now (its last answer
//!    within two heartbeat intervals, its disk not full) and does not say
//!    it is retiring (`meta-members.2`). Not that it can run the allowed
//!    hash: `meta-catalog.3` holds when a machine becomes a copy, at its
//!    add, and a learner already is one, so the page lets a learner that
//!    said other hashes since be promoted (the check found it does);
//! 5. a learner added only once the stored placement names it, and only
//!    one that does not say it is retiring and can run the allowed hash;
//! 6. a placement the step makes (not a place hint or the record's
//!    placement written as they are) names no machine anew that says it
//!    is retiring or cannot run the allowed hash, but a voter kept;
//! 7. a gone hint for a machine whose link is up at the step after it
//!    never counts: a twin of the run that never gets such a hint gives
//!    the same changes;
//! 8. a voter made a learner only from two voters, and only while it
//!    answers now.
//!
//! And the hand-back's and the lead hints' (HEAL 2.6), on runs that also
//! feed asks, lead hints, lead hints' records, stalled answers and
//! draining machines:
//! 9. a transfer only to a voter other than the leader that holds the
//!    commit index and answers now, that says neither draining nor
//!    retiring (`planner-hints.6`), and whose last answer did not say it
//!    is stalled (`watchdog.2`): never leadership to a learner, nor to a
//!    draining, retiring or stalled machine;
//! 10. a transfer only while no change for the group's log is in flight,
//!     and never within `won` ms of the last;
//! 11. a hand-back's transfer only to a machine that asked within half
//!     of `won`, since the gain, and that the home table names preferred
//!     at the step (`handback.1`);
//! 12. a transfer with no hand-back bit only to the last lead hint's
//!     machine, once the home table names it preferred: its record first
//!     (`planner-hints.3`), and never for a hint dropped;
//! 13. while a lead hint fed since the gain is kept (no transfer for it,
//!     not dropped), no hand-back's transfer to any other machine: a lead
//!     hint is never undone by a hand-back (`planner-hints.3`);
//! 14. a lead hint's record only for the last lead hint's machine, only
//!     until the home table first names it at a step, never for a hint
//!     dropped, and never again within `again` ms: so never once the home
//!     group picked again (`handback.5`).
//!
//! A lead hint is dropped, by the page's words (HEAL 2.6, "When a lead
//! hint is dropped"), once the table, having named its machine at a step,
//! names another, or once its machine is in neither the config nor the
//! stored placement, or is gone. A gone hint fed for its machine may or may
//! not make it gone (a stale one is passed over), so from then on this
//! check holds the hint to no property but 9 to 11.

use kernel::members::DRAINING;

use super::*;

/// One drawn run: the world as built, and its twin, which gets a gone
/// hint only when that hint's machine has no link at the next step.
struct Run {
    me: u8,
    now: u64,
    one: Built,
    twin: Built,
    /// Each follower's answers this check fed since the last gain: the
    /// highest index an accepted one held, and when the last came.
    heard: BTreeMap<u8, (u64, u64)>,
    flight: Flight,
    /// Gone hints the twin may get at the next step.
    hints: Vec<u8>,
    /// The last place hint fed, and the home table's next index.
    place_hint: Option<Vec<u8>>,
    home_at: u64,
    /// The next link number for a link that comes up.
    link: u32,
    /// Whether a fact the step reads changed since the last step: Node
    /// steps at each such fact (HEAL 2.5, "At rest"), so a tick comes only
    /// after a step, or after answers and time alone.
    stale: bool,
    /// The inputs so far, for a red run's report.
    trail: Vec<String>,
    /// How many of each change the run's steps gave, by kind, and how many
    /// gone hints the twin did not get.
    seen: BTreeMap<&'static str, u64>,
    /// Whether the run feeds the hand-back's inputs too.
    backs: bool,
    /// Each asker's last ask since the gain, when it came.
    asks: BTreeMap<u8, u64>,
    /// The last lead hint fed since the gain, and where it stands.
    hint: Option<(u8, Hinted)>,
    /// Whether the home table named the last lead hint's machine at a
    /// step since that hint came.
    hint_named: bool,
    /// The gone hints fed since the gain.
    fed: Vec<u8>,
    /// When the last transfer was given, and the lead hint's last record.
    moved: Option<u64>,
    hinted_at: Option<u64>,
    /// Each follower's last answer's stalled flag, since the gain.
    stalled: BTreeMap<u8, bool>,
}

/// Where a lead hint stands, as this check reads the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hinted {
    /// Kept: no transfer for it yet, and not dropped.
    Kept,
    /// Its transfer given, or, naming this server, named.
    Done,
    /// Dropped by the page's words.
    Dropped,
    /// A gone hint named its machine: kept or dropped, the check cannot
    /// tell.
    Unsure,
}

/// The change in flight, as the check saw it given and handled.
#[derive(Clone, Debug)]
enum Flight {
    None,
    /// Given, neither proposed nor dropped yet.
    Given(Got),
    /// Proposed at this index, not yet applied.
    Proposed(Got, u64),
    /// A gain whose log ends at this index.
    Gain(u64),
    /// A joint config, Raft's leave of it to be applied at this index or
    /// later: in flight until then.
    Leave(u64),
}

/// Whether a change goes into the group's log.
fn logged(g: &Got) -> bool {
    matches!(g, Got::Place(_) | Got::Learner(_) | Got::Promote(_) | Got::Grow(..) | Got::Demote(_) | Got::Remove(_))
}

/// A change, with waiting and resting as one: nothing.
fn change(g: &Got) -> Option<&Got> {
    if matches!(g, Got::Wait | Got::Rest) {
        None
    } else {
        Some(g)
    }
}

impl Run {
    fn new(w: &W, backs: bool) -> Run {
        let mut heard = BTreeMap::new();
        let mut stalled = BTreeMap::new();
        for &l in w.voters.iter().chain(&w.learners).filter(|&&l| l != w.me) {
            let (matched, age) = w.answers.get(&l).copied().unwrap_or((w.commit, Some(0)));
            if let Some(age) = age {
                heard.insert(l, (matched, NOW - age));
                stalled.insert(l, w.stalled.contains(&l));
            }
        }
        let asks = w.ask.map(|(l, age)| (l, NOW - age)).into_iter().collect();
        // The twin is built without a gone hint for a machine whose link
        // is up: the step drops such a hint before it reads it.
        let mut tw = w.clone();
        tw.gone_hints.retain(|&l| !matches!(w.m(l).st, St::Up(_)));
        let flight = match w.busy {
            _ if w.joint => Flight::Leave(w.applied.max(w.busy.unwrap_or(0)) + 1),
            Some(b) if w.applied < b => Flight::Gain(b),
            _ => Flight::None,
        };
        Run {
            me: w.me,
            now: NOW,
            one: w.build(),
            twin: tw.build(),
            heard,
            flight,
            hints: Vec::new(),
            place_hint: w.place_hint.clone(),
            home_at: 10,
            link: 100,
            stale: false,
            trail: Vec::new(),
            seen: BTreeMap::new(),
            backs,
            asks,
            hint: w.lead_hint.map(|h| (h, if w.gone_hints.contains(&h) { Hinted::Unsure } else { Hinted::Kept })),
            hint_named: false,
            fed: w.gone_hints.clone(),
            moved: None,
            hinted_at: None,
            stalled,
        }
    }

    /// Machine `l`'s row in the table, if any.
    fn row(&self, l: u8) -> Option<(u32, &members::Machine)> {
        let n = self.one.machines.server(peer(l))?;
        Some((n, self.one.machines.get(n)?))
    }

    fn says(&self, l: u8, flag: u8) -> bool {
        l != self.me && self.row(l).is_some_and(|(_, m)| m.says & flag != 0)
    }

    fn runs(&self, l: u8) -> bool {
        self.row(l).is_some_and(|(n, _)| self.one.words.runs(n, &HASH))
    }

    fn linked(&self, l: u8) -> bool {
        self.row(l).is_some_and(|(_, m)| m.link.is_some())
    }

    /// Whether follower `l` answers now, by the answers this check fed.
    fn answers_now(&self, l: u8) -> bool {
        !self.says(l, FULL) && self.heard.get(&l).is_some_and(|&(_, at)| self.now <= at + ANSWER)
    }

    fn in_flight(&self) -> bool {
        match self.flight {
            Flight::None => false,
            Flight::Given(_) | Flight::Leave(_) => true,
            Flight::Proposed(_, at) | Flight::Gain(at) => self.one.applied < at,
        }
    }

    /// The properties, on what a step or a tick gave.
    fn check(&self, got: &Got) -> Result<(), String> {
        let voters = letters(&self.one.voters);
        let learners = letters(&self.one.learners);
        let placed = letters(self.one.own.placement());
        let member = |x: u8| voters.contains(&x) || learners.contains(&x);
        let me = self.me;
        if logged(got) && self.in_flight() {
            return Err(format!("1: {got:?} while {:?} is in flight", self.flight));
        }
        match *got {
            Got::Remove(x) if voters.contains(&x) && voters.len() != 4 => {
                return Err(format!("2: voter {x} removed from {} voters", voters.len()));
            }
            Got::Remove(x) | Got::Demote(x) if x == me => return Err(format!("3: the leader taken by {got:?}")),
            Got::Promote(x) => self.promotable(&learners, x)?,
            Got::Grow(x, y) => {
                // Growth's joint change: only from one voter, two learners.
                if voters.len() != 1 || x == y {
                    return Err(format!("4: {got:?} from voters {voters:?}"));
                }
                self.promotable(&learners, x)?;
                self.promotable(&learners, y)?;
            }
            Got::Learner(x) => {
                if !placed.contains(&x) || member(x) {
                    return Err(format!("5: {x} added, not placed outside the config (placed {placed:?})"));
                }
                if self.says(x, RETIRING) || !self.runs(x) {
                    return Err(format!("5: {x} added, retiring or with no allowed hash"));
                }
            }
            Got::Place(ref new) | Got::First(ref new) => {
                let record = self.one.home.record(0).map(|r| letters(r.placement));
                if self.place_hint.as_ref() != Some(new) && record.as_ref() != Some(new) {
                    for &x in new.iter().filter(|&x| !placed.contains(x) && !voters.contains(x)) {
                        if self.says(x, RETIRING) || !self.runs(x) {
                            return Err(format!("6: {x} placed anew in {new:?}, retiring or with no allowed hash"));
                        }
                    }
                }
            }
            Got::Demote(x) if voters.len() != 2 || !self.answers_now(x) => {
                return Err(format!("8: voter {x} of {voters:?} made a learner, not answering now"));
            }
            Got::Transfer(x, back) => self.check_transfer(x, back)?,
            Got::Hint(h) => {
                let named = self.one.home.preferred(0) == peer(h);
                let again = self.hinted_at.is_some_and(|t| self.now < t + AGAIN);
                let kept = matches!(self.hint, Some((l, Hinted::Kept)) if l == h);
                let unsure = matches!(self.hint, Some((l, Hinted::Unsure)) if l == h);
                if !unsure && (!kept || named || self.hint_named || again) {
                    return Err(format!(
                        "14: a lead hint's record for {h}, the hint {:?}, named {named}, named before {}",
                        self.hint, self.hint_named
                    ));
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// Properties 9 to 13, on a transfer to `x`.
    /// Property 4: a learner promoted holds the commit, answers now and is
    /// not retiring.
    fn promotable(&self, learners: &[u8], x: u8) -> Result<(), String> {
        let holds = self.heard.get(&x).is_some_and(|&(matched, _)| matched >= self.one.commit);
        if !learners.contains(&x) || !holds || !self.answers_now(x) {
            return Err(format!("4: {x} promoted, not a learner that holds the commit and answers now"));
        }
        if self.says(x, RETIRING) {
            return Err(format!("4: {x} promoted, retiring"));
        }
        Ok(())
    }

    fn check_transfer(&self, x: u8, back: bool) -> Result<(), String> {
        let voters = letters(&self.one.voters);
        let holds = self.heard.get(&x).is_some_and(|&(matched, _)| matched >= self.one.commit);
        if x == self.me || !voters.contains(&x) || !holds || !self.answers_now(x) {
            return Err(format!("9: a transfer to {x}, not a voter that holds the commit and answers now"));
        }
        if self.says(x, DRAINING | RETIRING) || self.stalled.get(&x) == Some(&true) {
            return Err(format!("9: a transfer to {x}, draining, retiring or stalled"));
        }
        if self.in_flight() || self.moved.is_some_and(|t| self.now < t + WON) {
            return Err(format!(
                "10: a transfer while {:?} is in flight, or the last at {:?}",
                self.flight, self.moved
            ));
        }
        let named = self.one.home.preferred(0) == peer(x);
        if back {
            if !named || !self.asks.get(&x).is_some_and(|&t| self.now < t + WON / 2) {
                return Err(format!("11: a hand-back to {x}, named {named}, its ask {:?}", self.asks.get(&x)));
            }
            if let Some((h, Hinted::Kept)) = self.hint {
                if h != x {
                    return Err(format!("13: a hand-back to {x} while a lead hint for {h} is kept"));
                }
            }
        } else if !matches!(self.hint, Some((l, Hinted::Kept | Hinted::Unsure)) if l == x) || !named {
            return Err(format!("12: a transfer to {x} with no bit, the hint {:?}, named {named}", self.hint));
        }
        Ok(())
    }

    /// A step, or a tick, on both: the properties on the change, the same
    /// change from both, and what it starts.
    fn step(&mut self, tick: bool, d: &mut Draw) -> Result<(), String> {
        // The twin's gone hints: only those whose machine has no link now.
        for l in core::mem::take(&mut self.hints) {
            if self.linked(l) {
                *self.seen.entry("stale hint").or_default() += 1;
            } else {
                self.twin.heal.gone_hint(peer(l));
            }
        }
        let tick = tick && !self.stale;
        self.stale = false;
        let (got, twin) = if tick {
            (self.one.tick(self.now), self.twin.tick(self.now))
        } else {
            (self.one.step(self.now), self.twin.step(self.now))
        };
        self.trail.push(format!("{} at {}: {got:?}", if tick { "tick" } else { "step" }, self.now - NOW));
        self.hint_stands();
        self.check(&got)?;
        let kind = match got {
            Got::Place(_) => "place",
            Got::First(_) => "first",
            Got::Learner(_) => "add",
            Got::Promote(_) => "promote",
            Got::Grow(..) => "grow",
            Got::Demote(_) => "demote",
            Got::Remove(_) => "remove",
            Got::Update(_) => "update",
            Got::Dial(_) => "dial",
            Got::Transfer(_, true) => "hand-back",
            Got::Transfer(_, false) => "transfer",
            Got::Hint(_) => "hint",
            Got::Wait => "wait",
            Got::Rest => "rest",
        };
        *self.seen.entry(kind).or_default() += 1;
        if change(&got) != change(&twin) {
            return Err(format!("7: {got:?}, and {twin:?} with no hint for a linked machine"));
        }
        if let Got::Transfer(x, back) = got {
            self.moved = Some(self.now);
            if !back {
                self.hint = Some((x, Hinted::Done));
            }
        }
        if logged(&got) {
            self.flight = Flight::Given(got);
            return Ok(());
        }
        match got {
            Got::First(ref p) if d.one_in(2) => {
                self.home(&group(0, GroupKind::FirstPlacement, &[], &[], p, 0));
            }
            Got::Update(at) if d.one_in(2) => {
                let (v, l, p) = (letters(&self.one.voters), letters(&self.one.learners), self.placed());
                self.home(&group(0, GroupKind::Update, &v, &l, &p, at));
            }
            Got::Dial(l) if l != u8::MAX && d.one_in(2) => {
                let now = self.now;
                self.both(|b| b.reach(l, now));
            }
            Got::Hint(h) => {
                self.hinted_at = Some(self.now);
                if d.one_in(2) {
                    self.home(&hint(0, h));
                    self.trail.push(format!("hint record {h} applied"));
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// Where the lead hint stands at a step, by the page's words: one
    /// naming this server is done once the table names it; one whose
    /// machine the table named is dropped once it names another; one whose
    /// machine is in neither the config nor the stored placement, or is
    /// gone, is dropped.
    fn hint_stands(&mut self) {
        let Some((h, at)) = self.hint else { return };
        if !matches!(at, Hinted::Kept | Hinted::Unsure) {
            return;
        }
        let named = self.one.home.preferred(0) == peer(h);
        let member = self.one.voters.contains(&peer(h)) || self.one.learners.contains(&peer(h));
        let placed = self.one.own.placement().contains(&peer(h));
        let gone = h != self.me && self.row(h).is_some_and(|(_, m)| m.gone);
        let next = if named && h == self.me {
            Hinted::Done
        } else if (!named && self.hint_named) || !(member || placed) || gone {
            Hinted::Dropped
        } else {
            at
        };
        if at == Hinted::Unsure && next != Hinted::Done {
            // A gone hint may have dropped it already.
            self.hint = Some((h, Hinted::Unsure));
        } else {
            self.hint = Some((h, next));
        }
        if named {
            self.hint_named = true;
        }
    }

    fn placed(&self) -> Vec<u8> {
        letters(self.one.own.placement())
    }

    /// The home group applied `record`. One that does not fit its kind (an
    /// update of a drawn group with no stored placement) is refused there,
    /// on both alike, as if it were lost.
    fn home(&mut self, record: &[u8]) {
        let at = self.home_at;
        self.home_at += 1;
        let one = self.one.home.apply(at, record).is_ok();
        let twin = self.twin.home.apply(at, record).is_ok();
        assert_eq!(one, twin, "the twins' home tables");
    }

    /// An input to both, a fact the step reads.
    fn both(&mut self, f: impl Fn(&mut Built)) {
        f(&mut self.one);
        f(&mut self.twin);
        self.stale = true;
    }

    /// The change in flight: proposed, dropped or applied.
    fn handle(&mut self, d: &mut Draw) {
        match core::mem::replace(&mut self.flight, Flight::None) {
            Flight::Given(got) if d.one_in(3) => {
                self.both(|b| b.heal.dropped());
                self.trail.push(format!("{got:?} dropped"));
            }
            Flight::Given(got) => {
                let at = self.one.applied + 1 + d.below(2);
                self.both(|b| b.heal.proposed(at));
                self.trail.push(format!("{got:?} proposed at {at}"));
                self.flight = Flight::Proposed(got, at);
            }
            Flight::Proposed(got, at) => {
                self.trail.push(format!("{got:?} applied at {at}"));
                let mut v = letters(&self.one.voters);
                let mut l = letters(&self.one.learners);
                match got {
                    Got::Place(p) => {
                        self.both(|b| b.place(at, &p));
                        return;
                    }
                    Got::Learner(x) => l.push(x),
                    Got::Promote(x) => {
                        l.retain(|&y| y != x);
                        v.push(x);
                    }
                    Got::Grow(x, y) => {
                        l.retain(|&z| z != x && z != y);
                        v.extend([x, y]);
                        v.sort_unstable();
                        l.sort_unstable();
                        self.both(|b| {
                            b.config(at, &v, &l);
                            b.joint = true;
                        });
                        self.flight = Flight::Leave(at + 1);
                        return;
                    }
                    Got::Demote(x) => {
                        v.retain(|&y| y != x);
                        l.push(x);
                    }
                    Got::Remove(x) => {
                        v.retain(|&y| y != x);
                        l.retain(|&y| y != x);
                    }
                    _ => unreachable!("only a logged change is proposed"),
                }
                v.sort_unstable();
                l.sort_unstable();
                self.both(|b| b.config(at, &v, &l));
            }
            Flight::Leave(at) => {
                // Raft's leave of the joint config, applied: the same
                // voters, no longer joint.
                self.trail.push(format!("the leave applied at {at}"));
                let (v, l) = (letters(&self.one.voters), letters(&self.one.learners));
                self.both(|b| {
                    b.config(at, &v, &l);
                    b.joint = false;
                });
            }
            other => self.flight = other,
        }
    }

    /// One drawn input.
    fn input(&mut self, d: &mut Draw) -> Result<(), String> {
        let other = loop {
            let l = u8::try_from(d.below(u64::from(LETTERS))).unwrap();
            if l != self.me {
                break l;
            }
        };
        match d.below(if self.backs { 18 } else { 14 }) {
            0..=3 => self.step(false, d)?,
            4 => self.step(true, d)?,
            5 => {
                self.now += [10, ANSWER + 1, AGAIN, EVICT / 3][usize::try_from(d.below(4)).unwrap()];
                self.trail.push(format!("time to {}", self.now - NOW));
                let now = self.now;
                self.both(|b| b.machines_tick(now));
            }
            6 | 7 => {
                // An answer from a member: accepted, or one in three
                // refused, which says nothing of what it holds.
                let members: Vec<u8> = letters(&self.one.voters)
                    .into_iter()
                    .chain(letters(&self.one.learners))
                    .filter(|&l| l != self.me)
                    .collect();
                if let Some(&l) = members.get(usize::try_from(d.below(4)).unwrap()) {
                    // An answer is no fact a rest waits on.
                    let (now, stale) = (self.now, self.stale);
                    let stalled = self.backs && d.one_in(5);
                    if d.one_in(3) {
                        self.both(|b| b.heal.refused(peer(l), stalled, now));
                        self.heard.entry(l).or_insert((0, now)).1 = now;
                        self.trail.push(format!("{l} refused, stalled {stalled}"));
                    } else {
                        let matched = self.one.commit.saturating_sub(d.below(2));
                        self.both(|b| b.heal.answer(peer(l), matched, stalled, now));
                        let e = self.heard.entry(l).or_insert((matched, now));
                        *e = (e.0.max(matched), now);
                        self.trail.push(format!("{l} answered {matched}, stalled {stalled}"));
                    }
                    self.stalled.insert(l, stalled);
                    self.stale = stale;
                }
            }
            8 => self.handle(d),
            9 => {
                // The commit moves, and the group applies it, but never
                // past a proposed change or Raft's leave, which handle
                // applies.
                if !matches!(self.flight, Flight::Proposed(..) | Flight::Leave(_)) {
                    self.both(|b| {
                        b.commit += 1;
                        b.applied = b.commit;
                    });
                    self.trail.push(format!("applied {}", self.one.applied));
                }
            }
            10 => {
                if d.one_in(4) {
                    let mut h = d.some(&(0..LETTERS).collect::<Vec<u8>>(), 1, 3);
                    h.dedup();
                    let hp = peers(&h);
                    self.both(|b| b.heal.place_hint(&hp));
                    self.trail.push(format!("place hint {h:?}"));
                    self.place_hint = Some(h);
                } else {
                    self.one.heal.gone_hint(peer(other));
                    self.hints.push(other);
                    self.fed.push(other);
                    if let Some((h, Hinted::Kept)) = self.hint {
                        if h == other {
                            self.hint = Some((h, Hinted::Unsure));
                        }
                    }
                    self.stale = true;
                    self.trail.push(format!("gone hint {other}"));
                }
            }
            11 => {
                // A link to another machine comes up or goes down, or it
                // pings what it says.
                let now = self.now;
                match self.row(other).map(|(n, m)| (n, m.link)) {
                    Some((n, Some(link))) if d.one_in(2) => {
                        self.both(|b| b.machines.down(n, link));
                        self.trail.push(format!("{other} down"));
                    }
                    Some((n, Some(_))) => {
                        let kinds = if self.backs { 4 } else { 3 };
                        let says = [0, RETIRING, FULL, DRAINING][usize::try_from(d.below(kinds)).unwrap()];
                        self.both(|b| b.machines.ping(n, says, now, &mut members::Fx::new()));
                        self.trail.push(format!("{other} says {says}"));
                    }
                    _ => {
                        let link = self.link;
                        self.link += 1;
                        self.both(|b| b.up(other, link, now));
                        self.trail.push(format!("{other} up"));
                    }
                }
            }
            12 => {
                // A gain again: the log's last entry may be ahead of the
                // applied index.
                let last = self.one.applied + d.below(2);
                self.both(|b| b.heal.lead(last));
                self.heard.clear();
                self.hints.clear();
                self.place_hint = None;
                self.asks.clear();
                self.hint = None;
                self.hint_named = false;
                self.fed.clear();
                self.moved = None;
                self.hinted_at = None;
                self.stalled.clear();
                // A joint config is left by the new leader's Raft too.
                self.flight = if self.one.joint {
                    Flight::Leave(last.max(self.one.applied) + 1)
                } else if last > self.one.applied {
                    Flight::Gain(last)
                } else {
                    Flight::None
                };
                self.trail.push(format!("gain, last {last}"));
            }
            13 => self.handle(d),
            14 | 15 => {
                // A hand-back ask, most often from the member the home
                // table names preferred.
                let preferred = letter(self.one.home.preferred(0));
                let asker =
                    if preferred != u8::MAX && preferred != self.me && d.below(3) > 0 { preferred } else { other };
                let now = self.now;
                self.both(|b| b.heal.asked(peer(asker), now));
                self.asks.insert(asker, now);
                self.trail.push(format!("{asker} asked"));
            }
            16 => {
                // A lead hint, now and then naming this server.
                let h = if d.one_in(4) { self.me } else { other };
                self.both(|b| b.heal.lead_hint(peer(h)));
                // The same hint still kept keeps its record's time and
                // whether the table named it; any other starts afresh.
                match self.hint {
                    Some((l, Hinted::Kept | Hinted::Unsure)) if l == h => {}
                    _ => {
                        self.hinted_at = None;
                        self.hint_named = false;
                        let unsure = self.fed.contains(&h);
                        self.hint = Some((h, if unsure { Hinted::Unsure } else { Hinted::Kept }));
                    }
                }
                self.trail.push(format!("lead hint {h}"));
            }
            _ => {
                // The home group applied a lead hint's record that no
                // step of this copy asked: another copy's, or a planner's
                // record seen late.
                if d.one_in(3) {
                    let h = if d.one_in(2) { self.me } else { other };
                    self.home(&hint(0, h));
                    self.stale = true;
                    self.trail.push(format!("hint record {h} applied"));
                }
            }
        }
        Ok(())
    }
}

/// The properties on `worlds` drawn worlds of each seed, each stepped and
/// then run through `inputs` drawn inputs. Each kind of change, and a
/// stale hint, must come up at least `least` times, so that no property
/// holds only because nothing reached it.
///
/// With `backs`, the worlds are [`Draw::back_world`]'s and the runs feed
/// the hand-back's inputs too, and transfers with and without the bit and
/// lead hints' records must come up as often.
pub fn hold(seeds: &[u64], worlds: u32, inputs: u32, least: u64, backs: bool) -> Result<(), String> {
    let mut seen: BTreeMap<&'static str, u64> = BTreeMap::new();
    for &seed in seeds {
        let mut d = Draw(seed);
        for k in 0..worlds {
            let w = if backs { d.back_world() } else { d.world() };
            let mut run = Run::new(&w, backs);
            for i in 0..inputs {
                let before = run.one.applied;
                if let Err(why) = if i == 0 { run.step(false, &mut d) } else { run.input(&mut d) } {
                    let last = run.trail.len().saturating_sub(12);
                    return Err(format!(
                        "seed {seed}, world {k}, input {i} (applied {before}): {why}; the last inputs: {}; {w:?}",
                        run.trail[last..].join(", ")
                    ));
                }
            }
            for (k, n) in run.seen {
                *seen.entry(k).or_default() += n;
            }
        }
    }
    let mut kinds =
        vec!["place", "first", "add", "promote", "grow", "demote", "remove", "update", "dial", "stale hint"];
    if backs {
        kinds.extend(["hand-back", "transfer", "hint"]);
    }
    match kinds.iter().find(|k| seen.get(*k).copied().unwrap_or(0) < least) {
        Some(k) => Err(format!("{k} came up fewer than {least} times: {seen:?}")),
        None => Ok(()),
    }
}
