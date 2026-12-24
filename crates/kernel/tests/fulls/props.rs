//! Plain property checks over drawn runs (HEAL 2.11), read from what this
//! check fed and from the page's words, never from the kernel's choice:
//!
//! 1. A group given the level of its thread's space at drawn times, fed
//!    writes of every kind (plain, marked, ops, ttls, batches, room writes,
//!    bare marks, a call's hand-ins, whole and not) and calls, with free
//!    space, the reserve and the snapshot room going up and down: no data
//!    write is taken while short or low, each is refused `disk-full`; no
//!    call is taken while low; every write that is not data, and every
//!    call while short, is taken as a twin group with room takes it; and
//!    the first data write after the first post with room is taken. The
//!    twin is fed only what the group took, so at each step their answers,
//!    their sealed batches byte for byte and their rows must be the same.
//! 2. Healing's step on drawn worlds whose machines say full and stop
//!    saying it, as time passes past `evict.after`, this server's thread
//!    told short and room at drawn times: never a promotion or an add of
//!    a machine whose last ping said full; never a transfer but to a voter
//!    whose last ping did not say full; nor a placement that newly picks
//!    one full past `evict.after` from outside the config. A voter it
//!    leaves out is placed again by growth as a silent one is (HEAL 2.5,
//!    growth), and goes at four voters; the home record's longer placement
//!    goes in as home picked it (HEAL 2.2).

use alloc::collections::BTreeMap;

use kernel::full::Space;
use kernel::members::{self, FULL, RETIRING};
use wire::system::GroupKind;

use super::*;
use crate::heals::{group, letters, peer, Built, Draw, Got, St, AGAIN, ANSWER, EVICT, LETTERS, NOW, W};

// --- 1. The refusal ---------------------------------------------------

const ROWS_DRAWN: [&str; 3] = ["a", "b", "c"];
const FIELDS: [&str; 2] = ["f", "g"];
const ROOMS: [&str; 2] = ["ra", "rb"];
const GIVEN: [&[(&str, i32)]; 2] = [&[("x", 1)], &[("x", 2), ("y", 3)]];

/// A drawn write of any kind; with `plain`, only one a hand-in or a batch
/// may hold (no mark, no room write).
fn drawn(d: &mut Draw, plain: bool) -> It {
    let r = ROWS_DRAWN[usize::try_from(d.below(3)).unwrap()];
    let f = FIELDS[usize::try_from(d.below(2)).unwrap()];
    let n = i32::try_from(d.below(9)).unwrap();
    let kinds = if plain { 12 } else { 17 };
    // A hand-in never holds a touch (wire's read refuses one).
    let kind = match d.below(kinds) {
        10 if plain => 11,
        k => k,
    };
    match kind {
        0 => It::Set(r, n),
        1 => It::Field(r, f, n),
        2 => It::Insert(r, n),
        3 => It::Remove(r),
        4 => It::Unset(r, f),
        5 => It::GuardedSet(r, n),
        6 => It::GuardedRemove(r),
        7 => It::Add(r, f, n),
        8 => It::Max(r, f, n),
        9 => It::Merge(r, f, n),
        10 => It::Touch(r, 1 + d.below(40)),
        11 => It::Ttl(r, n, 1 + d.below(40)),
        12 => It::MarkedSet(r, n),
        13 => It::MarkedRemove(r),
        14 => It::Bare(u16::try_from(d.below(2)).unwrap()),
        15 => It::RoomSet(ROOMS[usize::try_from(d.below(2)).unwrap()], GIVEN[usize::try_from(d.below(2)).unwrap()]),
        _ => It::RoomRemove(ROOMS[usize::try_from(d.below(2)).unwrap()]),
    }
}

/// How often each case came, over every run.
#[derive(Debug, Default)]
pub struct Seen {
    pub refused: u64,
    pub kept: u64,
    pub retaken: u64,
    pub hands_refused: u64,
    pub wholes_refused: u64,
    pub batches_refused: u64,
    /// Data writes refused while low.
    pub low_refused: u64,
    /// Calls refused while low, and taken while short.
    pub calls_refused: u64,
    pub calls_short: u64,
    /// A level held by the band: free space at its line or past it, by
    /// less than the band; low's and short's.
    pub banded_low: u64,
    pub banded_short: u64,
    /// Short come by a batch handed `io`, with no post.
    pub by_rows: u64,
}

/// One drawn run of the refusal: the short group, its twin, and the space
/// as this check reckons it.
struct Run {
    short: J,
    twin: J,
    space: Space,
    free: Option<u64>,
    /// The bytes sealed and handed since a post, not yet written.
    pending: u64,
    reserve: u64,
    room: u64,
    /// The level, by the page's words: low comes below the threshold and
    /// goes at the threshold plus the band; short comes below the threshold
    /// plus the small room and goes at that line plus the band.
    level: Level,
    /// Whether a post with room came since the last data write while short.
    freed: bool,
    call: Call,
    /// The next number of stream 1, of the marks' stream and of the calls'
    /// stream, and the next number in the call's run.
    next: u64,
    marks: u64,
    calls: u64,
    run: u64,
    trail: Vec<String>,
}

impl Run {
    fn new() -> Run {
        let (mut short, mut twin) = (J::new(), J::new());
        let call = short.running("c");
        assert_eq!(twin.running("c"), call, "the twins' calls");
        let mut space = Space::new();
        space.reserve(RESERVE);
        space.room(ROOM);
        Run {
            short,
            twin,
            space,
            free: None,
            pending: 0,
            reserve: RESERVE,
            room: ROOM,
            level: Level::Room,
            freed: false,
            call,
            next: 100,
            marks: 100,
            calls: 100,
            run: 1,
            trail: Vec::new(),
        }
    }

    /// The level judged again: free space as posted less the bytes handed
    /// since, against each line, its band past it while its level holds.
    fn judge(&mut self) {
        let threshold = self.reserve.saturating_add(self.room);
        let band = |on: bool, line: u64| if on { line.saturating_add(BAND) } else { line };
        let low = band(self.level == Level::Low, threshold);
        let short = band(self.level != Level::Room, threshold.saturating_add(SMALL));
        self.level = match self.free.map(|f| f.saturating_sub(self.pending)) {
            Some(f) if f < low => Level::Low,
            Some(f) if f < short => Level::Short,
            _ => Level::Room,
        };
    }

    /// The space told of `changed`, read against the page: told if and
    /// only if the level changed, and the group's level set then.
    fn told(&mut self, was: Level, changed: bool) -> Result<(), String> {
        let now = self.level;
        same("the space's level", self.space.level(), now)?;
        same("told changed", changed, was != now)?;
        if changed {
            self.short.level(self.space.level());
        }
        if was != Level::Room && now == Level::Room {
            self.freed = true;
        }
        Ok(())
    }

    /// A post, a new reserve or a new room: the group's flag set from the
    /// space when it says short changed.
    fn space_input(&mut self, d: &mut Draw, seen: &mut Seen) -> Result<(), String> {
        let was = self.level;
        let threshold = self.reserve.saturating_add(self.room);
        let changed = match d.below(5) {
            0 => {
                self.reserve = [0, RESERVE, 2 * RESERVE][usize::try_from(d.below(3)).unwrap()];
                self.space.reserve(self.reserve)
            }
            1 => {
                self.room = [0, ROOM, 3 * ROOM][usize::try_from(d.below(3)).unwrap()];
                self.space.room(self.room)
            }
            _ => {
                let f = [
                    0,
                    threshold / 2,
                    threshold.saturating_sub(1),
                    threshold,
                    threshold + 1,
                    threshold + BAND - 1,
                    threshold + BAND,
                    threshold + SMALL - 1,
                    threshold + SMALL,
                    threshold + SMALL + BAND - 1,
                    threshold + SMALL + BAND,
                    threshold * 2,
                ][usize::try_from(d.below(12)).unwrap()];
                // io wrote none, some or all of the rows handed since.
                let written = [0, self.pending / 2, self.pending][usize::try_from(d.below(3)).unwrap()];
                self.free = Some(f);
                self.pending -= written;
                self.space.post(f, written)
            }
        };
        self.judge();
        let threshold = self.reserve.saturating_add(self.room);
        let free = self.free.map(|f| f.saturating_sub(self.pending));
        if self.level == Level::Low && free.is_some_and(|f| f >= threshold) {
            seen.banded_low += 1;
        }
        if self.level == Level::Short && free.is_some_and(|f| f >= threshold + SMALL) {
            seen.banded_short += 1;
        }
        self.trail.push(format!(
            "space: free {:?}, pending {}, threshold {}, level {:?}",
            self.free,
            self.pending,
            self.reserve + self.room,
            self.level
        ));
        self.told(was, changed)
    }

    /// One data write's or one non-data write's verdict, read against the
    /// page: refused if and only if it is data and the level is not room.
    fn verdict(&mut self, data: bool, refused: bool, what: &str, seen: &mut Seen) -> Result<(), String> {
        let level = self.level;
        let short = level != Level::Room;
        if refused != (data && short) {
            return Err(format!("{what}: refused {refused}, data {data}, level {level:?}"));
        }
        if refused {
            seen.refused += 1;
            seen.low_refused += u64::from(level == Level::Low);
        } else if short {
            seen.kept += 1;
        }
        if data && !short && self.freed {
            seen.retaken += 1;
            self.freed = false;
        }
        Ok(())
    }

    fn ask(&mut self, d: &mut Draw, seen: &mut Seen) -> Result<(), String> {
        let it = drawn(d, false);
        let number = if it.marked() {
            self.marks += 1;
            self.marks
        } else {
            self.next += 1;
            self.next
        };
        let a = self.short.ask_as(&it, number);
        let refused = a.iter().any(|s| s.code == DISK_FULL);
        self.trail.push(format!("ask {number} {it:?}: {a:?}"));
        if refused {
            refused_only("the refusal", &a, number)?;
        }
        self.verdict(it.data(), refused, &format!("{it:?}"), seen)?;
        if !refused {
            let b = self.twin.ask_as(&it, number);
            same(&format!("{it:?}: the twins' answers at once"), a, b)?;
            same("the twins' open batches", self.short.count(), self.twin.count())?;
        }
        Ok(())
    }

    fn batch(&mut self, d: &mut Draw, seen: &mut Seen) -> Result<(), String> {
        let n = 2 + d.below(2);
        let its: Vec<It> = (0..n).map(|_| drawn(d, true)).collect();
        self.next += 1;
        let number = self.next;
        self.short.next = number;
        let (_, a) = self.short.batch(&its);
        let refused = a.iter().any(|s| s.code == DISK_FULL);
        self.trail.push(format!("batch {number} {its:?}: {a:?}"));
        if refused {
            refused_only("the batch's refusal", &a, number)?;
            seen.batches_refused += 1;
        }
        self.verdict(its.iter().any(It::data), refused, &format!("batch {its:?}"), seen)?;
        if !refused {
            self.twin.next = number;
            let (_, b) = self.twin.batch(&its);
            same("the twins' batch answers", a, b)?;
        }
        Ok(())
    }

    fn hand(&mut self, d: &mut Draw, whole: bool, seen: &mut Seen) -> Result<(), String> {
        let n = 1 + d.below(3);
        let changes: Vec<Change> = (0..n)
            .map(|_| {
                self.run += 1 + d.below(2);
                (self.run, drawn(d, true))
            })
            .collect();
        let (a, numbers) = self.short.hand(self.call, &changes, whole);
        self.trail.push(format!("hand-in whole {whole} {changes:?}: {a:?} {numbers:?}"));
        let refusals: Vec<u64> =
            a.iter().zip(&numbers).filter(|(s, _)| s.code == DISK_FULL).map(|(_, &number)| number).collect();
        if whole {
            let data = changes.iter().any(|(_, it)| it.data());
            let refused = !refusals.is_empty();
            self.verdict(data, refused, &format!("whole {changes:?}"), seen)?;
            if refused {
                seen.wholes_refused += 1;
                same("refused once, at once, at its first change", refusals, vec![changes[0].0])?;
                return Ok(());
            }
            let (b, numbers_b) = self.twin.hand(self.call, &changes, true);
            same("the twins' whole hand-in answers", (a, numbers), (b, numbers_b))?;
            return Ok(());
        }
        let mut kept = Vec::new();
        for (number, it) in &changes {
            let refused = refusals.contains(number);
            self.verdict(it.data(), refused, &format!("change {number} {it:?}"), seen)?;
            if refused {
                seen.hands_refused += 1;
            } else {
                kept.push((*number, it.clone()));
            }
        }
        let others: Vec<(Said, u64)> = a.into_iter().zip(numbers).filter(|(s, _)| s.code != DISK_FULL).collect();
        let (b, numbers_b) =
            if kept.is_empty() { (Vec::new(), Vec::new()) } else { self.twin.hand(self.call, &kept, false) };
        same("the twins' hand-in answers", others, b.into_iter().zip(numbers_b).collect())
    }

    /// A call's take, read against the page: refused `disk-full` if and
    /// only if the level is low; taken, the twin takes it too.
    fn call(&mut self, seen: &mut Seen) -> Result<(), String> {
        self.calls += 1;
        let number = self.calls;
        let a = self.short.call_as("c", number);
        let refused = a.iter().any(|s| s.code == DISK_FULL);
        self.trail.push(format!("call {number}: {a:?}"));
        let low = self.level == Level::Low;
        if refused != low {
            return Err(format!("call {number}: refused {refused}, level {:?}", self.level));
        }
        if refused {
            refused_only("the call's refusal", &a, number)?;
            seen.calls_refused += 1;
            return Ok(());
        }
        seen.calls_short += u64::from(self.level == Level::Short);
        let b = self.twin.call_as("c", number);
        same("the twins' call answers", a, b)?;
        same("the twins' open batches", self.short.count(), self.twin.count())
    }

    fn through(&mut self, seen: &mut Seen) -> Result<(), String> {
        let (a, sent_a) = self.short.through();
        let (b, sent_b) = self.twin.through();
        self.trail.push(format!("through: {} and {} bytes", a.len(), b.len()));
        // The group's batch is handed `io`: it counts at once.
        let was = self.level;
        let bytes = u64::try_from(a.len()).unwrap();
        let changed = self.space.spent(bytes);
        self.pending += bytes;
        self.judge();
        if self.level != Level::Room && was == Level::Room {
            seen.by_rows += 1;
        }
        self.told(was, changed)?;
        same("the twins' sealed batches", a, b)?;
        same("the twins' answers at the commit, no disk-full among them", sent_a, sent_b)?;
        same("the twins' rows", self.short.rows(), self.twin.rows())
    }
}

/// `answers` are `disk-full` to `number` alone, once.
fn refused_only(what: &str, answers: &[Said], number: u64) -> Result<(), String> {
    hold(
        answers.len() == 1 && answers[0].ask == number && answers[0].code == DISK_FULL,
        &format!("{what}: {answers:?}"),
    )
}

/// Runs of `inputs` inputs on `runs` worlds from seed `seed`.
pub fn refusal(seed: u64, runs: u32, inputs: u32) -> Result<Seen, String> {
    let mut d = Draw(seed);
    let mut seen = Seen::default();
    for k in 0..runs {
        let mut r = Run::new();
        for _ in 0..inputs {
            let step = match d.below(17) {
                0..=2 => r.space_input(&mut d, &mut seen),
                3..=8 => r.ask(&mut d, &mut seen),
                9 => r.batch(&mut d, &mut seen),
                10 | 11 => r.hand(&mut d, false, &mut seen),
                12 => r.hand(&mut d, true, &mut seen),
                13 => r.call(&mut seen),
                _ => r.through(&mut seen),
            };
            if let Err(why) = step {
                return Err(format!("seed {seed} run {k}: {why}\n  {}", r.trail.join("\n  ")));
            }
        }
        if let Err(why) = r.through(&mut seen) {
            return Err(format!("seed {seed} run {k}, the last batch: {why}\n  {}", r.trail.join("\n  ")));
        }
        if r.short.end() != r.twin.end() {
            return Err(format!("seed {seed} run {k}: the twins' log ends differ"));
        }
    }
    Ok(seen)
}

// --- 2. Healing and full followers ------------------------------------

/// How often each case came, over every run.
#[derive(Debug, Default)]
pub struct Healed {
    pub steps: u64,
    pub full_learner: u64,
    pub full_gone: u64,
    pub removed_full: u64,
    pub promoted: u64,
    /// Transfers given while this server's thread was told short.
    pub handed_short: u64,
}

/// One drawn healing run: the built world and what this check fed it.
struct Heal {
    b: Built,
    me: u8,
    now: u64,
    /// When each machine's pings first said full, while they say it.
    since: BTreeMap<u8, u64>,
    /// The change in flight: given, and its index once proposed.
    flight: Option<(Got, Option<u64>)>,
    home_at: u64,
    /// Whether this server's thread is told short.
    short: bool,
    trail: Vec<String>,
}

impl Heal {
    fn new(w: &W) -> Heal {
        let mut since = BTreeMap::new();
        for l in w.others() {
            let m = w.m(l);
            if let St::Up(age) | St::Down(age) = m.st {
                if m.says & FULL != 0 {
                    since.insert(l, NOW - age);
                }
            }
        }
        Heal { b: w.build(), me: w.me, now: NOW, since, flight: None, home_at: 20, short: false, trail: Vec::new() }
    }

    fn full(&self, l: u8) -> bool {
        self.since.contains_key(&l)
    }

    fn full_gone(&self, l: u8) -> bool {
        self.since.get(&l).is_some_and(|&at| self.now > at + EVICT)
    }

    fn other(&self, d: &mut Draw) -> u8 {
        loop {
            let l = u8::try_from(d.below(u64::from(LETTERS))).unwrap();
            if l != self.me {
                return l;
            }
        }
    }

    fn step(&mut self, d: &mut Draw, seen: &mut Healed) -> Result<(), String> {
        let got = self.b.step(self.now);
        self.trail.push(format!("step at {}: {got:?}", self.now - NOW));
        seen.steps += 1;
        let learners = letters(&self.b.learners);
        if learners.iter().any(|&l| self.full(l)) {
            seen.full_learner += 1;
        }
        let config: Vec<u8> = letters(&self.b.voters).into_iter().chain(learners).collect();
        if config.iter().any(|&l| l != self.me && self.full_gone(l)) {
            seen.full_gone += 1;
        }
        match got {
            Got::Promote(x) | Got::Learner(x) if self.full(x) => {
                return Err(format!("{got:?}: its last ping said full"));
            }
            Got::Transfer(x, _) if self.full(x) => return Err(format!("{got:?}: its last ping said full")),
            Got::Transfer(x, _) if !letters(&self.b.voters).contains(&x) => {
                return Err(format!("{got:?}: not a voter"));
            }
            Got::Place(ref p) => {
                // The home record's longer placement goes in as it is
                // (HEAL 2.2): home picked it, not this step.
                let recorded = self.b.home.record(self.b.own.group()).map(|r| letters(r.placement));
                let placed = letters(self.b.own.placement());
                let picked = |x: u8| !placed.contains(&x) && !config.contains(&x);
                if recorded.as_ref() != Some(p) {
                    if let Some(x) = p.iter().find(|&&x| picked(x) && self.full_gone(x)) {
                        return Err(format!("{got:?} newly picks {x}, full past evict.after"));
                    }
                }
            }
            _ => {}
        }
        if let Got::Promote(_) = got {
            seen.promoted += 1;
        }
        if let Got::Transfer(..) = got {
            seen.handed_short += u64::from(self.short);
        }
        if let Got::Remove(x) = got {
            if self.full_gone(x) {
                seen.removed_full += 1;
            }
        }
        match got {
            Got::Place(_) | Got::Learner(_) | Got::Promote(_) | Got::Demote(_) | Got::Remove(_) => {
                if self.flight.is_none() {
                    self.flight = Some((got, None));
                }
            }
            Got::First(ref p) => {
                self.home_at += 1;
                let _ = self.b.home.apply(self.home_at, &group(0, GroupKind::FirstPlacement, &[], &[], p, 0));
            }
            Got::Update(at) => {
                let (v, l, p) = (letters(&self.b.voters), letters(&self.b.learners), letters(self.b.own.placement()));
                self.home_at += 1;
                let _ = self.b.home.apply(self.home_at, &group(0, GroupKind::Update, &v, &l, &p, at));
            }
            Got::Dial(l) if l != u8::MAX && d.one_in(2) => self.b.reach(l, self.now),
            _ => {}
        }
        Ok(())
    }

    /// The change in flight proposed, then applied.
    fn handle(&mut self) {
        match self.flight.take() {
            Some((got, None)) => {
                let at = self.b.applied + 1;
                self.b.heal.proposed(at);
                self.flight = Some((got, Some(at)));
            }
            Some((got, Some(at))) => {
                let mut v = letters(&self.b.voters);
                let mut l = letters(&self.b.learners);
                match got {
                    Got::Place(p) => return self.b.place(at, &p),
                    Got::Learner(x) => l.push(x),
                    Got::Promote(x) => {
                        l.retain(|&y| y != x);
                        v.push(x);
                    }
                    Got::Demote(x) => {
                        v.retain(|&y| y != x);
                        l.push(x);
                    }
                    Got::Remove(x) => {
                        v.retain(|&y| y != x);
                        l.retain(|&y| y != x);
                    }
                    _ => unreachable!("only a logged change is in flight"),
                }
                v.sort_unstable();
                l.sort_unstable();
                self.b.config(at, &v, &l);
            }
            None => {}
        }
    }

    /// A ping from machine `l` at now: full one time in two.
    fn ping(&mut self, l: u8, d: &mut Draw) {
        let Some(n) = self.b.machines.server(peer(l)) else { return };
        let flags = match d.below(6) {
            0..=2 => FULL,
            3 => FULL | RETIRING,
            _ => 0,
        };
        let mut fx = members::Fx::new();
        self.b.machines.ping(n, flags, self.now, &mut fx);
        if flags & FULL == 0 {
            self.since.remove(&l);
        } else {
            self.since.entry(l).or_insert(self.now);
        }
        self.trail.push(format!("ping {l} {flags} at {}", self.now - NOW));
    }
}

/// Runs of `inputs` inputs on `runs` drawn worlds from seed `seed`.
pub fn healing(seed: u64, runs: u32, inputs: u32) -> Result<Healed, String> {
    let mut d = Draw(seed);
    let mut seen = Healed::default();
    for k in 0..runs {
        let mut w = d.world();
        // One world in two starts with a member full.
        let followers: Vec<u8> = w.voters.iter().chain(&w.learners).copied().filter(|&l| l != w.me).collect();
        if !followers.is_empty() && d.one_in(2) {
            let l = followers[usize::try_from(d.below(u64::try_from(followers.len()).unwrap())).unwrap()];
            w = w.says(l, FULL);
        }
        let mut h = Heal::new(&w);
        for _ in 0..inputs {
            let r = match d.below(11) {
                0..=3 => h.step(&mut d, &mut seen),
                4 => {
                    h.now += [10, ANSWER + 1, AGAIN, EVICT / 3, EVICT + 1][usize::try_from(d.below(5)).unwrap()];
                    let now = h.now;
                    h.b.machines_tick(now);
                    h.trail.push(format!("time to {}", now - NOW));
                    Ok(())
                }
                5 | 6 => {
                    let l = h.other(&mut d);
                    h.ping(l, &mut d);
                    Ok(())
                }
                7 | 8 => {
                    let followers: Vec<u8> = letters(&h.b.voters).into_iter().chain(letters(&h.b.learners)).collect();
                    for l in followers.into_iter().filter(|&l| l != h.me) {
                        if !d.one_in(4) {
                            h.b.heal.answer(peer(l), h.b.commit, false, h.now);
                            if let Some(n) = h.b.machines.server(peer(l)) {
                                let mut fx = members::Fx::new();
                                h.b.machines.frame(n, h.now, &mut fx);
                            }
                        }
                    }
                    Ok(())
                }
                9 => {
                    h.handle();
                    Ok(())
                }
                _ => {
                    h.short = !h.short;
                    h.b.heal.short(h.short);
                    h.trail.push(format!("short {}", h.short));
                    Ok(())
                }
            };
            if let Err(why) = r {
                return Err(format!("seed {seed} run {k}: {why}\n  {}", h.trail.join("\n  ")));
            }
        }
    }
    Ok(seen)
}

/// Property 1 over three seeds of 200 drawn runs of 60 inputs, each case
/// reached.
fn no_data_write_is_taken_while_short() -> Result<(), String> {
    for seed in [11, 12, 13] {
        let seen = refusal(seed, 200, 60)?;
        let reached = seen.refused > 0
            && seen.kept > 0
            && seen.retaken > 0
            && seen.hands_refused > 0
            && seen.wholes_refused > 0
            && seen.batches_refused > 0
            && seen.low_refused > 0
            && seen.calls_refused > 0
            && seen.calls_short > 0
            && seen.banded_low > 0
            && seen.banded_short > 0
            && seen.by_rows > 0;
        if !reached {
            return Err(format!("seed {seed}: a case not reached: {seen:?}"));
        }
    }
    Ok(())
}

/// Property 2 over three seeds of 300 drawn worlds of 60 inputs, each case
/// reached.
fn healing_never_promotes_a_full_follower() -> Result<(), String> {
    for seed in [21, 22, 23] {
        let seen = healing(seed, 300, 60)?;
        let reached = seen.full_learner > 0 && seen.full_gone > 0 && seen.removed_full > 0 && seen.promoted > 0;
        if !(reached && seen.handed_short > 0) {
            return Err(format!("seed {seed}: a case not reached: {seen:?}"));
        }
    }
    Ok(())
}

/// The two checks, as rows.
pub const ROWS: Table = &[
    ("no_data_write_is_taken_while_short", no_data_write_is_taken_while_short),
    ("healing_never_promotes_a_full_follower", healing_never_promotes_a_full_follower),
];
