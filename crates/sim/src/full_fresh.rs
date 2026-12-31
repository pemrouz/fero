//! The `fresh` monitor (server/DESIGN.md 2.13; spec/DISK.md 5.1, clause
//! (3)): what answers a fresh read holds every entry that was committed, by
//! the commit marks on every server's disk, as the read was asked. It holds
//! both ways a server is asked one:
//!
//! - a point (call 9), the app's own or a handler's `get({ fresh: true })`,
//!   at its end, a take's kind 12 item;
//! - a client's fresh `SUB` (spec/READS.md pick 4), as the thread that took
//!   it hands out its first `SNAP`.

use crate::full::{FullWorld, Setting};
use crate::num::ix;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::vec::Vec;
use kernel::NodeIn;
use wire::frame;

/// A client's `SUB`: its server, link and number.
type Sub = (u32, u32, u64);

/// The fresh reads asked and not answered.
#[derive(Debug, Default)]
pub(crate) struct Fresh {
    /// Each point, by its server and number: its resource's number, and a
    /// group the highest commit index on any server's disk at the call.
    points: BTreeMap<(u32, u64), (u64, [u64; 2])>,
    /// Each client's fresh `SUB`: its resource, its group and that index as
    /// a thread took it.
    subs: BTreeMap<Sub, ([u8; 16], u16, u64)>,
}

impl Fresh {
    /// A server's next life numbers its points and links from 1: the last
    /// life's are gone.
    pub(crate) fn down(&mut self, server: u32) {
        self.points.retain(|&(at, _), _| at != server);
        self.subs.retain(|&(at, _, _), _| at != server);
    }
}

impl FullWorld {
    /// The highest commit index of a group on any server's disk.
    fn commit(&self, id: [u8; 16], group: u16) -> u64 {
        let up = (0..self.cfg.servers).filter(|&s| !self.root.stale(s, id));
        up.filter_map(|s| self.hard_commit(s, id, group)).max().unwrap_or(0)
    }

    /// At a call 9 of `server` on resource `number`: the resource's number,
    /// and for each of its groups that index, which a reached point's copy
    /// must have applied. A resource not open is Node's to refuse: it gives
    /// no groups.
    pub(crate) fn commits(&self, server: u32, number: u64) -> (u64, [u64; 2]) {
        let id = self.servers[ix(server)].numbers.get(&number);
        (number, id.map_or([0; 2], |&id| [self.commit(id, 0), self.commit(id, 1)]))
    }

    pub(crate) fn point_asked(&mut self, server: u32, point: u64, want: (u64, [u64; 2])) {
        self.counters.fresh_asked += 1;
        let old = self.fresh.points.insert((server, point), want);
        assert!(old.is_none(), "monitor: fresh: server {server} gave point {point} twice in a life");
    }

    /// Before a thread takes a client's frame: each fresh `SUB` in it. A
    /// plain one on the same number ends the wait of the one before.
    pub(crate) fn sub_asked(&mut self, server: u32, input: &NodeIn<'_>) {
        let mut part = Vec::new();
        let (link, f) = match input {
            NodeIn::Frame { link, bytes } => (*link, *bytes),
            NodeIn::Part { link, list, bytes } => {
                wire::tape::part_of(bytes, list, &mut part).expect("a frame routed in part has the messages listed");
                (*link, &part[..])
            }
            _ => return,
        };
        if self.is_member(server, link) {
            return;
        }
        let Ok(f) = frame::read(f, frame::CAP) else { return };
        for m in f.messages().filter(|m| m.verb == frame::SUB) {
            let Ok(s) = wire::flow::sub(m.body) else { return };
            self.fresh.subs.remove(&(server, link, s.sub));
            if m.flags & wire::flow::FRESH != 0 {
                let want = self.commit(s.resource, s.group);
                self.fresh.subs.insert((server, link, s.sub), (s.resource, s.group, want));
            }
        }
    }

    /// After a thread's step: each fresh `SUB` it answered. One it ended has
    /// no answer: its client asks another server.
    pub(crate) fn subs_answered(&mut self, server: u32, thread: u32) {
        let Self { servers, fresh, .. } = self;
        let s = &servers[ix(server)];
        for (link, f) in &s.threads[ix(thread)].out.frames {
            if fresh.subs.range((server, *link, 0)..=(server, *link, u64::MAX)).next().is_none() {
                continue;
            }
            let f = frame::read(f, frame::CAP).expect("full: a frame a Node hands out reads");
            for m in f.messages().filter(|m| [frame::SNAP, frame::END].contains(&m.verb)) {
                let sub = wire::num::Reader::new(m.body).varint().expect("full: a sub's message has its number");
                let Some((id, g, want)) = fresh.subs.remove(&(server, *link, sub)) else { continue };
                if m.verb == frame::END {
                    continue;
                }
                let number = s.numbers.iter().filter(|n| *n.1 == id).map(|n| *n.0).max();
                // A picture that waited for its link's room may go after its
                // copy did.
                let Some((copy, _)) = number.and_then(|n| s.holder(n, g)?.group(n, g)) else { continue };
                let applied = copy.applied();
                assert!(
                    applied >= want,
                    "monitor: fresh: server {server} answered a client's fresh read, sub {sub} of link {link}, with \
                     group {g} applied to {applied}, below the commit index {want} a copy held as it was asked"
                );
            }
        }
    }

    /// The `fresh` monitor at a take's kind 12 item: the point was asked
    /// and not ended before, and, when reached, the server's copy of each
    /// group of its resource has applied what the call saw committed.
    pub(crate) fn fresh_ended(&mut self, server: u32, body: &[u8]) {
        let mut b = wire::num::Reader::new(body);
        let point = b.varint().expect("monitor: fresh: a kind 12 item names its point");
        let state = b.u8().expect("monitor: fresh: a kind 12 item says whether it was reached");
        assert!(
            b.is_done() && state <= 1,
            "monitor: fresh: server {server}'s kind 12 item for point {point} is not one form"
        );
        let (number, want) = self.fresh.points.remove(&(server, point)).unwrap_or_else(|| {
            panic!("monitor: fresh: server {server} ended point {point}, not asked or ended before")
        });
        if state == 1 {
            self.counters.fresh_not += 1;
            return;
        }
        self.counters.fresh_reached += 1;
        let s = &self.servers[ix(server)];
        for (g, w) in (0u16..).zip(want) {
            let (group, _) = s.holder(number, g).and_then(|n| n.group(number, g)).unwrap_or_else(|| {
                panic!("monitor: fresh: server {server} reached point {point} of a resource not open")
            });
            assert!(
                group.applied() >= w,
                "monitor: fresh: server {server} reached point {point} with group {g} applied to {}, below the commit \
                 index {w} a copy held at the call",
                group.applied()
            );
            if self.setting == Setting::One {
                continue;
            }
            // A read of the rows (call 6) answers as of the group's last
            // gather, so it must give the rows of an index from `w` on.
            let from = s.hub.gathered.get(&(number, g)).copied().unwrap_or(0);
            if let Some(i) = self.missed(server, number, g, from, w) {
                panic!(
                    "monitor: fresh: server {server} reached point {point} with group {g} gathered to {from}: a read \
                     misses the change of entry {i}, committed at the call"
                );
            }
        }
    }

    /// The `fresh` monitor at a take's kind 10 item: with a thread a group,
    /// a group of the resource that holds rows was gathered, or a read of
    /// them (call 6) gives none.
    pub(crate) fn opened_gathered(&self, server: u32, number: u64) {
        let s = &self.servers[ix(server)];
        for g in (0..2u16).filter(|_| self.setting != Setting::One) {
            let Some((group, chunks)) = s.holder(number, g).and_then(|n| n.group(number, g)) else { continue };
            let mut rows = 0u64;
            group.rows(chunks, &mut |_, _, _| rows += 1);
            assert!(
                rows == 0 || s.hub.gathered.contains_key(&(number, g)),
                "monitor: fresh: server {server} says resource {number} is open with group {g}, of {rows} rows, never \
                 gathered"
            );
        }
    }

    /// The first entry of a group's log on `server` after `from`, up to
    /// `w`, that changes a row, unless a read as of the last take, at
    /// `from`, gives the rows of some index from `w` to the last applied:
    /// every row the entries up to it changed was not there at that take,
    /// and their last change of it removed the whole row (SURFACE 5.15).
    fn missed(&self, server: u32, number: u64, group: u16, from: u64, w: u64) -> Option<u64> {
        let s = &self.servers[ix(server)];
        let (g, chunks) = s.holder(number, group).and_then(|n| n.group(number, group))?;
        let (id, mut keys, mut out) = (s.numbers[&number], wire::value::Keys::default(), Vec::new());
        let (mut first, mut made) = (None, BTreeSet::new());
        for i in from + 1..=g.applied() {
            let batch = self.held(server, id, group, i).map_or(&[][..], |h| h.1);
            let read = (!batch.is_empty()).then(|| wire::batch::read(batch, &mut keys));
            for r in read.map(|b| b.expect("full: a batch of a server's log reads")).iter().flat_map(|b| b.records()) {
                let wire::record::Body::Change { change, .. } = r.body else { continue };
                let key = change.rows().bytes();
                if *first.get_or_insert(i) > w || g.read(chunks, key, &mut out).is_some() {
                    return first.filter(|&f| f <= w);
                }
                if change.ty() == wire::change::Type::Remove && change.path().left() == 0 {
                    made.remove(key);
                } else {
                    made.insert(key.to_vec());
                }
            }
            if i >= w && made.is_empty() {
                return None;
            }
        }
        first
    }
}
