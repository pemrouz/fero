//! A fresh point (server/DESIGN.md 2.13): the main thread asks, by call 9,
//! for Raft's read index of each group of a resource, and hears, by a
//! take's kind 12 item, when this server's copy of every group has applied
//! it, or that the point ended first.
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
//!
//! **A fresh read of a client's** (`get.3`; spec/READS.md picks 2 to 5): a
//! one-time read's `SUB` with its flag set. Where this copy leads its
//! group, it waits here: those that came in one step for one group are one
//! round, a point of that group alone numbered from 2^32 up, past any the
//! main thread asks, so they share one read index. Once the round is
//! reached `flow` serves each as it came, from a fold at or past that
//! index. A lead lost, the wait past and a close end each `retry`, and a
//! table lost to a live server `moved`, there; its client's `END`, its
//! number used again and its link's end drop it.
//!
//! A resource this server follows has no copy here: its point's read
//! indexes are asked of its holder, on the link to it, and each comes back
//! as the same fact (spec/DISK.md 2.13). A holder that does not lead yet lets
//! an ask go, so one with no answer is asked again at each tick.
//!
//! Every read index a point or a round asks waits for a look at the
//! group's folder that began after it was asked, where the copy that
//! answers for the group stands (`consensus/voice.rs`; spec/DISK.md 2.5).

use alloc::collections::BTreeSet;
use alloc::string::String;
use alloc::vec::Vec;

use rule::rule;
use wire::code::{MOVED, RETRY};
use wire::num::{ix, put_varint};
use wire::tape::{Hand, MOST_TARGET};

use crate::line::item;
use crate::live::{remote, KEPT};
use crate::node::{HandTo, Node, NodeOut, IN};
use crate::resource::Resource;

/// How a point ends: reached, or not, its readers then sent to a server
/// when one is known.
type Ends<'t> = Result<(), Option<&'t str>>;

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
    /// The groups it still waits on, of those this Node holds or a round's
    /// one group: until each one's copy has applied up to its read index.
    waits: [bool; 2],
    /// A round's `SUB`s: each its link, its sub number and its body.
    subs: Vec<(u32, u64, Vec<u8>)>,
}

impl Node {
    /// Call 9: a fresh point of resource `number`. Gives its number.
    pub(crate) fn fresh(&mut self, number: u64, out: &mut NodeOut) -> u64 {
        assert!(
            self.resources.contains_key(&number),
            "kernel: a fresh point of a resource not open is the caller's fault (server/DESIGN.md 2.13)"
        );
        let point = self.point_next;
        assert!(
            point <= MOST_TARGET,
            "kernel: a life's fresh points pass 2^32, Raft's target bound (SHAPES 10.1, call 9; server/DESIGN.md 2.13)"
        );
        self.point_next += 1;
        self.fresh_group(number, point, out);
        point
    }

    /// Point `point` of resource `number`, on the groups this Node holds:
    /// call 9's, or form 11's (spec/SHELL.md 2.15), numbered by the hub.
    pub(crate) fn fresh_group(&mut self, number: u64, point: u64, out: &mut NodeOut) {
        let r = &self.resources[&number];
        let held = [r.holds(0), r.holds(1)];
        if r.groups.iter().flatten().any(|h| h.leader.is_none()) && self.followed_on(number).is_none() {
            self.point_ended(number, point, false);
            return;
        }
        self.point_open(number, point, held, out);
    }

    /// Asks the read index of each group in `waits` for a new point.
    fn point_open(&mut self, number: u64, point: u64, waits: [bool; 2], out: &mut NodeOut) {
        let at = self.ticked.then_some(self.now);
        let p = Point { resource: number, at, index: [None; 2], waits, subs: Vec::new() };
        self.points.insert(point, p);
        self.indexes(number, point, waits, out);
    }

    /// Asks for the read index of each group in `waits` for point `point`, of
    /// its holder where another start of this root holds the table.
    fn indexes(&mut self, number: u64, point: u64, waits: [bool; 2], out: &mut NodeOut) {
        let id = self.resources[&number].id;
        let groups = (0..2u16).filter(|&g| waits[ix(u32::from(g))]);
        let Some(holder) = self.followed_on(number) else {
            return out.reads.extend(groups.map(|g| (id, g, point)));
        };
        let mut msg = Vec::new();
        for g in groups {
            msg.clear();
            self.drive.as_ref().expect(IN).ask_read((id, g), point, &mut msg);
            self.send(holder, &msg, out);
        }
    }

    /// The read indexes the points of table `number` still wait for are asked
    /// where its groups are now: of its next holder, or here.
    pub(crate) fn indexes_again(&mut self, number: u64, out: &mut NodeOut) {
        let wants = |p: &Point| core::array::from_fn(|g| p.waits[g] && p.index[g].is_none());
        let of = self.points.iter().filter(|(_, p)| p.resource == number && wants(p) != [false; 2]);
        for (point, waits) in of.map(|(&n, p)| (n, wants(p))).collect::<Vec<_>>() {
            self.indexes(number, point, waits, out);
        }
    }

    /// A fresh `SUB` that came on `link`, `body` its message's: into this
    /// step's round where this copy leads its group, else ended `moved` or
    /// `retry`. One for a group not here is `flow`'s to end: false.
    pub(crate) fn fresh_sub(&mut self, link: u32, s: &wire::flow::Sub<'_>, body: &[u8], out: &mut NodeOut) -> bool {
        let Some(&number) = self.ids.get(&s.resource) else { return false };
        let group = ix(u32::from(s.group));
        let Some(h) = self.resources[&number].groups.get(group).and_then(Option::as_ref) else { return false };
        let (leads, leader) = (h.term.is_some(), h.leader.filter(|&l| l != self.me));
        // What its number held in `flow` ends, as at any `SUB`.
        self.end_sub(remote(link), s.sub);
        if !leads {
            let to = leader.map(|l| String::from(self.address_of(l)));
            self.unserved(link, s.sub, to.as_deref().filter(|a| !a.is_empty()), out);
            return true;
        }
        let asked = |r: &&([u8; 16], u16, u64)| r.2 > MOST_TARGET && r.0 == s.resource && r.1 == s.group;
        let round = out.reads.iter().find(asked).map_or(MOST_TARGET + 1 + self.rounds, |r| r.2);
        if !self.points.contains_key(&round) {
            self.rounds += 1;
            self.point_open(number, round, core::array::from_fn(|g| g == group), out);
        }
        self.points.get_mut(&round).expect("kernel: a round just opened").subs.push((link, s.sub, body.to_vec()));
        true
    }

    /// A fresh `SUB` ended with no picture: `moved` to `to`, or `retry`.
    fn unserved(&mut self, link: u32, sub: u64, to: Option<&str>, out: &mut NodeOut) {
        let mut msg = Vec::new();
        let code = if to.is_some() { MOVED } else { RETRY };
        wire::flow::put_end(&mut msg, sub, code, to, None).expect("kernel: an END fits a message");
        self.send(link, &msg, out);
    }

    /// The `SUB`s waiting on `link`, all or the one numbered `sub`, go with
    /// no `END`.
    pub(crate) fn fresh_dropped(&mut self, link: u32, sub: Option<u64>) {
        for p in self.points.values_mut() {
            p.subs.retain(|s| s.0 != link || sub.is_some_and(|n| n != s.1));
        }
    }

    /// Point `n` is over: a main thread's ends, a round's `SUB`s are served
    /// or end `moved` or `retry`.
    fn point_over(&mut self, n: u64, ends: Ends<'_>, out: &mut NodeOut) {
        let Some(p) = self.points.remove(&n) else { return };
        if n <= MOST_TARGET {
            self.point_ended(p.resource, n, ends.is_ok());
        }
        for (link, sub, body) in p.subs {
            match ends {
                Ok(()) => self.serve(remote(link), wire::flow::sub(wire::flow::FRESH, &body).expect(KEPT)),
                Err(to) => self.unserved(link, sub, to, out),
            }
        }
    }

    /// The rounds of resource `number`, those of `group` or all, are over,
    /// not reached: the group's lead is lost, so Raft dropped the read
    /// indexes asked of it, or the resource closed, or its table is lost to
    /// the server at `to`.
    pub(crate) fn rounds_over(&mut self, number: u64, group: Option<u16>, to: Option<&str>, out: &mut NodeOut) {
        let of = |p: &Point| p.resource == number && group.is_none_or(|g| p.waits[ix(u32::from(g))]);
        self.points_over(Err(to), out, |n, p| n > MOST_TARGET && of(p));
    }

    /// Each point `of` names is over, in point order.
    fn points_over(&mut self, ends: Ends<'_>, out: &mut NodeOut, mut of: impl FnMut(u64, &mut Point) -> bool) {
        let over: Vec<u64> = self.points.iter_mut().filter_map(|(&n, p)| of(n, p).then_some(n)).collect();
        for n in over {
            self.point_over(n, ends, out);
        }
    }

    /// Raft fact 9: the read index `index` for `point` on `group` of
    /// resource `number`. One for a point Node does not hold, of another
    /// resource, or for a group that has its index is passed over.
    pub(crate) fn read_index(&mut self, number: u64, group: u16, index: u64, point: u64, out: &mut NodeOut) {
        let g = ix(u32::from(group));
        let Some(p) = self.points.get_mut(&point) else { return };
        if p.resource != number || p.index[g].is_some() {
            return;
        }
        p.index[g] = Some(index);
        self.reach(number, group, out);
    }

    /// Marks each point of resource `number` whose read index on `group`
    /// this copy has applied, and ends each point both groups reached.
    pub(crate) fn reach(&mut self, number: u64, group: u16, out: &mut NodeOut) {
        if self.points.is_empty() {
            return;
        }
        let g = ix(u32::from(group));
        let Some(h) = self.resources.get(&number).and_then(|r| r.groups[g].as_ref()) else { return };
        let applied = h.g.applied();
        self.points_over(Ok(()), out, |_, p| {
            // `raft-readindex.4`: a fresh read answers from a fold that has
            // reached its index. Off, from the fold as its read state finds
            // it.
            if p.resource == number && p.index[g].is_some_and(|i| rule!("raft-readindex.4", applied >= i, off = true)) {
                p.waits[g] = false;
            }
            p.resource == number && p.waits == [false; 2]
        });
    }

    /// At a tick: a point asked before the life's first tick is timed from
    /// it, each point open `fresh_ms` or more ends not reached, and those left
    /// of a table this server follows are asked again.
    pub(crate) fn fresh_deadlines(&mut self, out: &mut NodeOut) {
        let (now, wait) = (self.now, self.fresh_ms);
        self.points_over(Err(None), out, |_, p| now >= p.at.get_or_insert(now).saturating_add(wait));
        let open: BTreeSet<u64> = self.points.values().map(|p| p.resource).collect();
        for number in open.into_iter().filter(|&n| self.followed_on(n).is_some()).collect::<Vec<_>>() {
            self.indexes_again(number, out);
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
    /// (spec/SHELL.md 2.15).
    pub(crate) fn fresh_gathered(&mut self) {
        let kept = core::mem::take(&mut self.reached);
        for (number, point) in kept {
            if self.resources.get(&number).is_some_and(Resource::untaken) {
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
    /// not yet gathered too (SHAPES 10.3, kind 12), and their halves. Its
    /// rounds' `SUB`s end `retry`.
    pub(crate) fn fresh_closed(&mut self, number: u64, out: &mut NodeOut) {
        self.rounds_over(number, None, None, out);
        self.points.retain(|_, p| p.resource != number);
        self.ended.retain(|&(r, _, _)| r != number);
        self.halves.retain(|_, h| h.0 != number);
        self.reached.retain(|h| h.0 != number);
    }
}

/// A point's kind 12 item, at a take's gathering: its number, then 0 for
/// reached or 1 for not.
pub(crate) fn ended_item(items: &mut Vec<u8>, point: u64, reached: bool) {
    item(items, wire::line::item::FRESH, |b| {
        put_varint(b, point);
        b.push(u8::from(!reached));
    });
}
