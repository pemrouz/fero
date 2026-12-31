//! A check of the app's own on each write (spec/RULES.md): a stand-in for
//! Node, which keeps the writes in line, and for the main thread, which runs
//! the check; and what each write must be to have been checked on the row it
//! changed.
//!
//! [`Checks`] keeps a line for each slot. A look tries all that wait there,
//! up to the first that changes nothing, and gives each one's row before and
//! after it. The word that comes back takes them up to the check's first no,
//! if the slot's log end is still the one the look read.
//!
//! [`Audit`] holds the log and the answers to the check run alone.

use alloc::collections::{BTreeMap, VecDeque};
use alloc::vec::Vec;

use crate::num::{ix, ix64, len64};
use crate::words::{slot_of, AnswerOut, Ask, CallId, Judged, Verdict, RULE};

use super::copy::Copy;
use super::draws::Draw;
use super::plain::{no_leader, try_one, Pair};
use super::record::{Item, What};
use super::state::{State, Wrong};
use super::steps::Did;
use super::tree::{value_out, Tree};

/// The app's check of a run, drawn by its seed.
#[derive(Clone, Copy, Debug)]
pub struct Check(u64);

impl Check {
    pub fn draw(d: &mut Draw) -> Check {
        Check(d.below(3))
    }

    /// Whether it takes a write that leaves the second of a row that is the
    /// first.
    fn takes(self, (now, next): &Pair) -> bool {
        let sum = |t: &Option<Tree>| {
            let bytes = t.as_ref().map_or(Vec::new(), value_out);
            bytes.iter().fold(7_u64, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x100_0000_01b3)) >> 7
        };
        match self.0 {
            // By the row it leaves alone.
            0 => !sum(next).is_multiple_of(4),
            // By both rows: one that refuses often, and one that does not.
            1 => (sum(next) ^ sum(now)) % 2 == 0,
            _ => !(sum(next) ^ sum(now)).is_multiple_of(5),
        }
    }
}

/// The writes that wait in one slot, in the order they came, and the look
/// that is out.
#[derive(Debug, Default)]
struct Line {
    asks: VecDeque<Ask>,
    look: Option<Look>,
}

/// The rows a look found, the log end it read, none for any, and the
/// kernel's name for that.
type Look = (Vec<Pair>, Option<(u64, u64)>, super::kernel_copy::Stamp);

/// The answers that leave a copy, the model's and the kernel's, which is
/// asked too when the run goes beside.
#[derive(Debug, Default)]
pub struct Outs {
    pub model: Vec<AnswerOut>,
    pub kernel: Vec<AnswerOut>,
    pub beside: bool,
}

impl Outs {
    /// Both judge the write `a`.
    fn judge(&mut self, c: &mut Copy, a: &Ask) -> Judged {
        let j = c.p.judge(a, &mut self.model);
        if self.beside {
            assert_eq!(c.k.judge(core::slice::from_ref(a), &mut self.kernel), [j], "the judgement of {a:?}");
        }
        j
    }
}

/// The checked writes one server keeps.
#[derive(Debug)]
pub struct Checks {
    check: Check,
    lines: [Line; 2],
}

impl Checks {
    pub fn new(check: Check) -> Checks {
        Checks { check, lines: Default::default() }
    }

    pub fn takes(&mut self, ask: Ask) {
        self.lines[ix(slot_of(&ask.body.key().partition))].asks.push_back(ask);
    }

    /// The asks it holds.
    pub fn asks(&self) -> impl Iterator<Item = &Ask> {
        self.lines.iter().flat_map(|l| &l.asks)
    }

    /// The copy leads no more: each ask in line is told so, and no look is
    /// out. With `stale`, the mistake, all stay, and each word is taken.
    pub fn lost(&mut self, stale: bool, out: &mut Vec<AnswerOut>) {
        for l in &mut self.lines {
            if stale {
                l.look.iter_mut().for_each(|l| l.1 = None);
            } else {
                out.extend(core::mem::take(l).asks.iter().map(no_leader));
            }
        }
    }

    /// The word for the look out in `slot`, if one is, on the copy `c`; or,
    /// now and then a while later, a look at what waits there.
    pub fn turn(&mut self, slot: u32, d: &mut Draw, c: &mut Copy, audit: &mut Audit, out: &mut Outs) -> Did {
        let (check, line, mut did) = (self.check, &mut self.lines[ix(slot)], Did::new());
        let Some((seen, stamp, name)) = line.look.take() else {
            while !line.asks.is_empty() && !d.one_in(4) {
                let seen = c.p.look(line.asks.iter());
                if out.beside {
                    let rows: Vec<_> = seen.iter().map(|(a, b)| [a, b].map(|t| t.as_ref().map(value_out))).collect();
                    assert_eq!(c.k.look(line.asks.make_contiguous()), rows, "a look at {:?}", line.asks);
                }
                if !seen.is_empty() {
                    did.extend((seen.len() > 1).then_some("a look for many writes"));
                    line.look = Some((seen, Some(c.p.stamp(slot)), c.k.stamp(slot)));
                    break;
                }
                let a = line.asks.pop_front().expect("one waits");
                let j = out.judge(c, &a);
                did.push(if j.logged() { "a write logged with no check" } else { "a write that needs no check" });
            }
            return did;
        };
        let moved = stamp.is_some_and(|s| c.p.stamp(slot) != s);
        assert!(!out.beside || moved == (c.k.stamp(slot) != name), "whether slot {slot} moved since its look");
        if moved && c.p.wrong != Some(Wrong::Blind) {
            did.push("a clash of checked writes");
            return did;
        }
        for pair in seen {
            let Some(a) = line.asks.pop_front() else { break };
            if check.takes(&pair) {
                out.judge(c, &a);
                did.push("a checked write judged");
                continue;
            }
            let (before, j) = (c.p.records(), c.p.refuse(&a, &mut out.model));
            if out.beside {
                assert_eq!(c.k.refuse(&a, &mut out.kernel), j, "the refusal of {a:?}");
            }
            if j.verdict == Verdict::Refused(RULE) {
                audit.noes.insert((a.session, a.link_ask), (before, a));
                did.push("a write its check refused");
            }
            if c.p.wrong != Some(Wrong::Past) {
                break;
            }
        }
        did
    }
}

/// The log and the answers, held to the check run alone.
#[derive(Debug)]
pub struct Audit {
    check: Check,
    /// The committed records read so far, folded.
    state: State,
    /// The last number each stream has in each slot.
    last: BTreeMap<(u32, u64), u64>,
    /// The refusals not yet told: how many records were at the log end each
    /// was judged on, and its ask.
    noes: BTreeMap<CallId, (u64, Ask)>,
}

impl Audit {
    pub fn new(check: Check) -> Audit {
        let (state, last, noes) = Default::default();
        Audit { check, state, last, noes }
    }

    /// `records` are the committed log's. Those from stream `from` on are
    /// checked writes.
    ///
    /// # Panics
    /// When one landed on a row its check refuses it on, twice, or out of
    /// its writer's order.
    pub fn log(&mut self, records: &[Item], from: u64, at: &str) {
        for it in &records[ix64(self.state.records)..] {
            let now = self.state.rows.get(&it.key).and_then(|r| r.value.clone());
            let slot = slot_of(&it.key[0]);
            self.state.fold(it, 1);
            if it.numbers.stream < from {
                continue;
            }
            let last = self.last.insert((slot, it.numbers.stream), it.numbers.number);
            assert!(last.is_none_or(|l| l < it.numbers.number), "a write landed twice or out of order, {at}: {it:?}");
            if matches!(it.what, What::Change { .. }) {
                let next = self.state.rows.get(&it.key).and_then(|r| r.value.clone());
                assert!(self.check.takes(&(now, next)), "a write landed on a row its check refuses, {at}: {it:?}");
            }
        }
    }

    /// The answer of `call` left. `records` are the committed log's.
    ///
    /// # Panics
    /// When it is a refusal the check does not give on the row as it was, or
    /// left before that row had committed.
    pub fn told(&mut self, call: CallId, records: &[Item], at: &str) -> bool {
        let Some((before, a)) = self.noes.remove(&call) else { return false };
        assert!(before <= len64(records), "a refusal left before the row it read had committed, {at}: {a:?}");
        let mut state = State::default();
        records[..ix64(before)].iter().for_each(|it| drop(state.fold(it, 1)));
        let pair = try_one(&mut state, &a);
        assert!(pair.is_some_and(|p| !self.check.takes(&p)), "a refusal its check does not give, {at}: {a:?}");
        true
    }
}
