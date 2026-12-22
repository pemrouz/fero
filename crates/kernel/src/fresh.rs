//! A fresh point (server/DESIGN.md 2.13, as built at S5c): the main thread
//! asks, by call 9, for Raft's read index of each group of a resource, and
//! hears, by a take's kind 12 item, when this server's copy of every group
//! has applied it, or that the point ended first.
//!
//! Node numbers points from 1 in a life. At the call, a resource whose
//! groups do not both have a leader known ends its point not reached at
//! once, since Raft drops a read index the copy cannot send to a leader.
//! Otherwise each group's `ReadIndex` goes out in `NodeOut::reads`, and
//! each read index comes back as Raft fact 9. A group is reached once its
//! copy has applied up to its read index; Node looks again at each such
//! fact and each `Apply`. A point still open at the first `Tick` at or past
//! its call's time plus `fresh_ms` ends not reached; a point asked before
//! the life's first tick is timed from that tick. A close drops the
//! resource's points with no item, those ended and not yet gathered by a
//! take among them.

use alloc::vec::Vec;

use wire::num::{ix, put_varint};
use wire::tape::MOST_TARGET;

use crate::line::item;
use crate::node::{HandTo, Node, NodeOut, Resource};
use wire::tape::Hand;

/// SHAPES 10.3's kind 12, a fresh point ended.
pub(crate) const FRESH_ENDED: u8 = 12;

/// One open fresh point.
#[derive(Debug)]
pub(crate) struct Point {
    /// The resource's number.
    resource: u64,
    /// The steady time of its call, in milliseconds; none until the life's
    /// first tick.
    at: Option<u64>,
    /// Each group's read index, once Raft gave it.
    index: [Option<u64>; 2],
    /// Whether each group's copy has applied up to its read index.
    reached: [bool; 2],
    /// The groups this Node holds: both under `Threads::One`.
    held: [bool; 2],
}

impl Node {
    /// Call 9: a fresh point of resource `number`. Gives its number.
    pub(crate) fn fresh(&mut self, number: u64, out: &mut NodeOut) -> u64 {
        let r = self
            .resources
            .get(&number)
            .expect("kernel: a fresh point of a resource not open is the caller's fault (server/DESIGN.md 2.13)");
        let point = self.point_next;
        assert!(
            point <= MOST_TARGET,
            "kernel: a life's fresh points pass 2^32, Raft's target bound (SHAPES 10.4; server/DESIGN.md 2.13)"
        );
        self.point_next += 1;
        if r.groups.iter().flatten().any(|h| h.leader.is_none()) {
            self.ended.push((number, point, false));
            return point;
        }
        let at = self.ticked.then_some(self.now);
        let held = [true, true];
        self.points.insert(point, Point { resource: number, at, index: [None; 2], reached: [false; 2], held });
        for g in 0..2u16 {
            out.reads.push((r.id, g, point));
        }
        point
    }

    /// Raft fact 9: the read index `index` for `point` on `group` of
    /// resource `number`. One for a point Node does not hold, of another
    /// resource, or for a group that has its index is passed over.
    pub(crate) fn read_index(&mut self, number: u64, group: u16, index: u64, point: u64) {
        let g = ix(u32::from(group));
        let Some(p) = self.points.get_mut(&point) else { return };
        if p.resource != number || p.index[g].is_some() {
            return;
        }
        p.index[g] = Some(index);
        self.reach(number, group);
    }

    /// Marks each point of resource `number` whose read index on `group`
    /// this copy has applied, and ends each point both groups reached, in
    /// point order.
    pub(crate) fn reach(&mut self, number: u64, group: u16) {
        let g = ix(u32::from(group));
        let Some(r) = self.resources.get(&number) else { return };
        let Some(h) = r.groups[g].as_ref() else { return };
        let applied = h.g.applied();
        let mut done = Vec::new();
        for (&n, p) in &mut self.points {
            if p.resource != number {
                continue;
            }
            if p.index[g].is_some_and(|i| applied >= i) {
                p.reached[g] = true;
            }
            if p.reached.iter().zip(p.held).all(|(r, h)| *r || !h) {
                done.push(n);
            }
        }
        for n in done {
            self.points.remove(&n);
            self.point_ended(number, n, true);
        }
    }

    /// At a tick: a point asked before the life's first tick is timed from
    /// it, and each point open `fresh_ms` or more ends not reached.
    pub(crate) fn fresh_deadlines(&mut self) {
        let (now, wait) = (self.now, self.fresh_ms);
        for p in self.points.values_mut() {
            p.at.get_or_insert(now);
        }
        let due: Vec<u64> = self
            .points
            .iter()
            .filter(|(_, p)| p.at.is_some_and(|a| now >= a.saturating_add(wait)))
            .map(|(&n, _)| n)
            .collect();
        for n in due {
            if let Some(p) = self.points.remove(&n) {
                self.point_ended(p.resource, n, false);
            }
        }
    }

    /// Form 11 (spec/SHELL.md 2.15, as built at HT1): point `point` of
    /// resource `number`, numbered by the hub, on this thread's group.
    pub(crate) fn fresh_group(&mut self, number: u64, point: u64, out: &mut NodeOut) {
        let r = &self.resources[&number];
        let held = [r.holds(0), r.holds(1)];
        if r.groups.iter().flatten().any(|h| h.leader.is_none()) {
            self.point_ended(number, point, false);
            return;
        }
        let id = r.id;
        let at = self.ticked.then_some(self.now);
        self.points.insert(point, Point { resource: number, at, index: [None; 2], reached: [false; 2], held });
        for g in (0..2u16).filter(|&g| held[ix(u32::from(g))]) {
            out.reads.push((id, g, point));
        }
    }

    /// A point's own half ended: under `Threads::One` the point ended;
    /// under `Threads::Group` group 1's thread hands its half to the home
    /// thread (form 6), and the home thread waits for it. A half reached is
    /// kept until the main thread may read what it reached
    /// ([`Node::fresh_gathered`]).
    fn point_ended(&mut self, number: u64, point: u64, reached: bool) {
        let Some(r) = self.resources.get(&number) else { return };
        if self.thread.is_none() {
            self.ended.push((number, point, reached));
        } else if r.holds(0) {
            self.halves.entry(point).or_insert((number, [None; 2])).1[0] = Some(reached);
            self.fresh_joined(number, point);
        } else if reached {
            self.reached.push((number, point));
        } else {
            self.fresh_half(number, point, true);
        }
    }

    /// Form 6, to the home thread.
    fn fresh_half(&mut self, number: u64, point: u64, ended: bool) {
        let h = Hand::FreshHalf { resource: number, point, ended };
        crate::handoff::hand(&mut self.handing, HandTo::Group { resource: number, group: 0 }, &h);
    }

    /// At each step's end, on group 1's thread: the halves reached go home
    /// once no change their group applied waits for a gather. The home
    /// thread may give kind 12 in a take that did not gather this thread,
    /// and a read of these rows then answers as of the last gather
    /// (spec/SHELL.md 2.15, as built at HT3, after its review, 1).
    pub(crate) fn fresh_gathered(&mut self) {
        let kept = core::mem::take(&mut self.reached);
        for (number, point) in kept {
            if self.resources.get(&number).is_some_and(Resource::ungathered) {
                self.reached.push((number, point));
            } else {
                self.fresh_half(number, point, false);
            }
        }
    }

    /// On the home thread: once both halves of point `point` ended, its
    /// kind 12, reached when both were.
    pub(crate) fn fresh_joined(&mut self, number: u64, point: u64) {
        if let Some((_, [Some(a), Some(b)])) = self.halves.get(&point).copied() {
            self.halves.remove(&point);
            self.ended.push((number, point, a && b));
        }
    }

    /// A close: the resource's points go, with no item, those ended but
    /// not yet gathered too (SHAPES 10.3, kind 12), and their halves.
    pub(crate) fn fresh_closed(&mut self, number: u64) {
        self.points.retain(|_, p| p.resource != number);
        self.ended.retain(|&(r, _, _)| r != number);
        self.halves.retain(|_, h| h.0 != number);
        self.reached.retain(|h| h.0 != number);
    }
}

/// A point's kind 12 item, at a take's gathering: its number, then 0 for
/// reached or 1 for not.
pub(crate) fn ended_item(items: &mut Vec<u8>, point: u64, reached: bool) {
    item(items, FRESH_ENDED, |b| {
        put_varint(b, point);
        b.push(u8::from(!reached));
    });
}
