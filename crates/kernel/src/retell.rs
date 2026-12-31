//! What a write sent again is told past its kept answer (spec/SURFACE.md
//! 5.8 pick 16).
//!
//! A kept answer is a code and one version (`streams.rs`), which is all a
//! plain write's answer says. What an op made, a batch's list, a refused
//! batch's item and a `fenced`'s fence are not kept: the log holds them, in
//! the entry whose index the kept answer has. So the judge notes of such a
//! write what its records will not say, how many each of its items made and
//! which gives a result ([`plan`]), and Node reads that entry with it
//! ([`Group::retell`]): from the group's ring while it holds it, as the
//! copy applies it, or by a feed of that one entry from the journal, as a
//! log reader below the ring has one (`live.rs`). No plain write pays for
//! it, and no copy keeps more.
//!
//! An entry that the log no longer holds, or whose records do not match the
//! ask, leaves the kept answer alone.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use flow::Ask;
use wire::ask::Write;
use wire::batch::Batch;
use wire::change::{Change, Steps};
use wire::code::{DONE, FENCED};
use wire::edit::Step;
use wire::num::{ix, len64, put_varint};
use wire::op::{of_whole, put_number, Op};
use wire::record::{Body, Numbers, Outcome, Record};
use wire::text::put_bytes;
use wire::value::{part, Part};
use wire::{Reader, Refused, Version};

use crate::apply::slot_of_row;
use crate::chunks::Chunks;
use crate::effect::Answer;
use crate::group::Group;
use crate::index::Id;
use crate::judge::{lock_of, Sent};
use crate::live::{group_no, Feed};
use crate::node::{LogRead, Node, NodeOut};
use crate::resource::HELD;
use crate::whole::{put_item, put_list};

/// The link a feed of one entry for this names, which no reader has: `io`
/// numbers its links up from 1, and 0 is the local one.
pub(crate) const RETELL_LINK: u32 = u32::MAX;

/// The most bytes the plans waiting for their entries take in one Node, a
/// fixed charge each with them. One more is answered `retry`.
const WAITING_MOST: u64 = 4 << 20;

/// What one answer that waits is charged past its plan's bytes.
const WAITING_COST: u64 = 128;

/// What an item of a batch taken made: one record; one whose value is its
/// result; a merge's, one a key on a row there; a push's, one an item on an
/// array there.
const ONE: u8 = 0;
const RESULT: u8 = 1;
const MERGE: u8 = 2;
const PUSH: u8 = 3;

/// An ask's name in an entry: its stream, its number and its slot.
type Name = (u64, u64, u16);

/// An answer that waits for the entry its first one's records are in.
#[derive(Debug)]
pub(crate) struct Waits {
    name: Name,
    answer: Answer,
    plan: Vec<u8>,
}

impl Waits {
    fn cost(&self) -> u64 {
        len64(&self.plan) + WAITING_COST
    }
}

/// The answers of a Node that wait, by resource, group and the index of the
/// entry; what they cost; and how many feeds of one entry were made.
#[derive(Debug, Default)]
pub(crate) struct Retells {
    by: BTreeMap<(u64, u16, u64), Vec<Waits>>,
    cost: u64,
    feeds: u64,
}

impl Retells {
    /// A close: what waits on a group of resource `number` goes with it, as
    /// its groups' own waiting answers do.
    pub(crate) fn closed(&mut self, number: u64) {
        self.by.retain(|k, _| k.0 != number);
        self.cost = self.by.values().flatten().map(Waits::cost).sum();
    }
}

/// Puts in `out` what the answer to an ask in `slot`, `sent`, whose first
/// write is `first` and whose kept answer has `code`, said past its kept
/// one: the ask's name, how many items its list has, 0 for a write alone,
/// and then an item after the other: of one taken, what it made; of one
/// refused, its row's key and its lock's name, empty for none. Gives false
/// when the kept answer is all it said.
#[cold]
pub(crate) fn plan(out: &mut Vec<u8>, slot: u16, sent: &Sent<'_>, first: &Write<'_>, code: u8) -> bool {
    let batch = !first.next.is_empty();
    let made = !matches!(first.op, None | Some(Op::Merge | Op::Touch));
    if !(batch || (code == DONE && made) || code == FENCED) {
        return false;
    }
    let writes = || core::iter::once(*first).chain(first.more().map_while(Result::ok));
    out.clear();
    put_varint(out, sent.stream);
    put_varint(out, sent.number);
    put_varint(out, u64::from(slot));
    put_varint(out, if batch { writes().map(|_| 1).sum() } else { 0 });
    for w in writes() {
        if code != DONE {
            put_bytes(out, w.change.rows().bytes());
            put_bytes(out, lock_of(&w).map_or(&[], |l| l.name.as_bytes()));
            continue;
        }
        let kind = match w.op {
            None | Some(Op::Touch) => ONE,
            Some(Op::Merge) => MERGE,
            Some(Op::Push) => PUSH,
            Some(_) => RESULT,
        };
        out.push(kind);
        if kind >= MERGE {
            let of = match w.change.value().map(part) {
                Some(Ok(Part::Object(fields))) => fields.map(|_| 1).sum(),
                Some(Ok(Part::Array(items))) => items.map(|_| 1).sum(),
                _ => 0,
            };
            put_varint(out, w.change.path().left());
            put_varint(out, of);
        }
    }
    true
}

/// The name a plan starts with.
fn name(r: &mut Reader<'_>) -> Result<Name, Refused> {
    Ok((r.varint()?, r.varint()?, u16::try_from(r.varint()?).map_err(|_| Refused::PastEnd)?))
}

/// A record's numbers, its row's key, and its change if it has one, of a
/// kind a write makes.
fn of<'a>(rec: &Record<'a>) -> Option<(Numbers, Steps<'a>, Option<Change<'a>>)> {
    match rec.body {
        Body::Change { numbers, change } => Some((numbers, change.rows(), Some(change))),
        Body::Outcome { numbers, row, .. } => Some((numbers, row, None)),
        _ => None,
    }
}

impl Group {
    /// The records of `batch` that `waits`, sorted by name, wait for, each
    /// under its ask's name, in the batch's order within one.
    fn records_of<'a>(&self, batch: &Batch<'a>, waits: &[Waits]) -> Vec<(Name, Record<'a>)> {
        let mask = self.opts.mask();
        let mut recs: Vec<_> = batch
            .records()
            .filter_map(|rec| {
                let (n, row, _) = of(&rec)?;
                let ask = (n.stream, n.number);
                let w = waits.get(waits.partition_point(|w| (w.name.0, w.name.1) < ask))?;
                ((w.name.0, w.name.1) == ask).then(|| ((ask.0, ask.1, slot_of_row(&row, mask)), rec))
            })
            .collect();
        recs.sort_by_key(|r| r.0);
        recs
    }

    /// Adds to `a`, a kept answer, what the first one said past it, by its
    /// `plan` and the records `recs` its write made: the fence a `fenced`
    /// names, and in `out` the bytes that go with it, a result, a list or a
    /// refused item's place, none for none. `None` when the records are not
    /// the plan's.
    fn retell(&self, c: &Chunks, plan: &[u8], recs: &[Record<'_>], a: &mut Answer, out: &mut Vec<u8>) -> Option<()> {
        let mut r = Reader::new(plan);
        let (.., slot) = name(&mut r).ok()?;
        let items = r.varint().ok()?;
        if a.code != DONE {
            // A batch refused has one record, with its refused item's key.
            let [rec] = recs else { return None };
            let (_, row, _) = of(rec)?;
            let mut on = Vec::new();
            for n in 0..items.max(1) {
                let (key, lock) = (r.bytes().ok()?, r.bytes().ok()?);
                if key == row.bytes() {
                    on.push((n, lock));
                }
            }
            let [(n, lock)] = on[..] else { return None };
            if a.code == FENCED {
                a.current = Some(self.fences.applied_of(slot, lock));
            }
            if items != 0 {
                put_varint(out, n);
            }
            return Some(());
        }
        let mut recs = recs.iter();
        let mut made = Vec::new();
        if items != 0 {
            put_list(out, items);
        }
        for _ in 0..items.max(1) {
            let kind = r.u8().ok()?;
            let mut rec = recs.next()?;
            made.clear();
            if kind >= MERGE {
                let (left, items) = (r.varint().ok()?, r.varint().ok()?);
                // On nothing there, the operand went whole, in one record.
                let whole = of(rec)?.2.is_some_and(|c| c.path().left() == left);
                if !whole {
                    for _ in 1..items {
                        rec = recs.next()?;
                    }
                }
                if kind == PUSH {
                    // The index set last is a text, its digits.
                    let length = match of(rec)?.2?.path().last() {
                        _ if whole => items,
                        Some(Step::Text(at)) => at.parse::<u64>().ok()?.checked_add(1)?,
                        _ => return None,
                    };
                    put_number(&mut made, of_whole(length));
                }
            }
            let version = match rec.body {
                Body::Change { change, .. } => {
                    if kind == RESULT {
                        made.extend_from_slice(change.value()?);
                    }
                    Version::new(0, rec.seq).ok()
                }
                // A remove of nothing's is its row's, unless a later write
                // has moved it.
                Body::Outcome { row, outcome: Outcome::Nothing, .. } => {
                    let now = match self.find(c, row.bytes()) {
                        Some(Id::Row(r)) => c.place(r).applied(),
                        _ => Version::ZERO,
                    };
                    Some(now).filter(|v| v.number() < rec.seq)
                }
                _ => return None,
            };
            let result = Some(&made[..]).filter(|m| !m.is_empty());
            if items != 0 {
                put_item(out, version, result);
            } else {
                out.extend_from_slice(result?);
            }
        }
        recs.next().is_none().then_some(())
    }
}

impl Node {
    /// Keeps `answer` to an ask of group `group` of resource `number` until
    /// the entry at `at` says the rest of it, by `plan`. False when what
    /// waits takes too much room.
    pub(crate) fn retell_later(&mut self, (number, group, at): (u64, u16, u64), answer: Answer, plan: &[u8]) -> bool {
        let Ok(name) = name(&mut Reader::new(plan)) else { return false };
        let w = Waits { name, answer, plan: plan.to_vec() };
        let cost = self.retells.cost + w.cost();
        if cost > WAITING_MOST {
            return false;
        }
        self.retells.cost = cost;
        self.retells.by.entry((number, group, at)).or_default().push(w);
        true
    }

    /// What a feed for this was given: its entry, or that the log starts
    /// past it.
    pub(crate) fn retell_fed(&mut self, sub: u64, read: &LogRead<'_>, out: &mut NodeOut) {
        let Some(f) = self.feeds.get_mut(&(RETELL_LINK, sub)) else { return };
        let key @ (number, group, at) = (f.resource, f.group, f.to - 1);
        let entry = match *read {
            LogRead::From { first, .. } if first <= at => {
                (f.owed, f.next) = (false, Some(first));
                return;
            }
            LogRead::From { .. } => None,
            LogRead::Past { index, batch, .. } if index == at => Some(batch),
            LogRead::Past { .. } => return,
        };
        self.feeds.remove(&(RETELL_LINK, sub));
        self.fx.clear();
        self.retell_from(key, entry);
        self.answers(number, group, None, out);
    }

    /// Makes each answer of group `group` of `number` that waits for an
    /// entry at hand: one the ring holds. Each other one below what the
    /// copy has applied gets a feed of its entry from the journal, once.
    pub(crate) fn retell_near(&mut self, number: u64, group: u16) {
        if self.retells.by.is_empty() {
            return;
        }
        let applied = self.resources[&number].groups[ix(u32::from(group))].as_ref().expect(HELD).g.applied();
        let keys = (number, group, 0)..=(number, group, applied);
        let ats: Vec<u64> = self.retells.by.range(keys).map(|(k, _)| k.2).collect();
        for at in ats {
            if let Some(entry) = self.flow.entry(group_no(number, group), at).map(<[u8]>::to_vec) {
                self.retell_from((number, group, at), Some(&entry));
                continue;
            }
            let (link, to) = (RETELL_LINK, at + 1);
            let its = |f: &Feed| f.link == link && (f.resource, f.group, f.to) == (number, group, to);
            if !self.feeds.values().any(its) {
                self.retells.feeds += 1;
                let (sub, ask) = (self.retells.feeds, Ask::From(at));
                let feed = Feed { link, sub, resource: number, group, to, next: None, owed: true, ask };
                self.feeds.insert((link, sub), feed);
            }
        }
    }

    /// Makes each answer that waits for the entry `key` names, from its
    /// bytes, or as kept when the log no longer holds it, into the step's
    /// effects, to go as any answer does.
    pub(crate) fn retell_from(&mut self, key: (u64, u16, u64), entry: Option<&[u8]>) {
        let Some(mut waits) = self.retells.by.remove(&key) else { return };
        waits.sort_by_key(|w| w.name);
        let r = &self.resources[&key.0];
        let g = &r.groups[ix(u32::from(key.1))].as_ref().expect(HELD).g;
        let batch = entry.and_then(|e| wire::batch::read(e, &mut self.keys).ok());
        let recs = batch.as_ref().map_or_else(Vec::new, |b| g.records_of(b, &waits));
        for w in waits {
            self.retells.cost -= w.cost();
            let (mut a, mut value) = (w.answer, Vec::new());
            let from = recs.partition_point(|r| r.0 < w.name);
            let to = recs.partition_point(|r| r.0 <= w.name);
            let mine: Vec<Record<'_>> = recs[from..to].iter().map(|r| r.1).collect();
            if g.retell(&r.chunks, &w.plan, &mine, &mut a, &mut value).is_some() && !value.is_empty() {
                self.fx.end(a, &value, None);
            } else {
                self.fx.answers.push(a);
            }
        }
    }
}
