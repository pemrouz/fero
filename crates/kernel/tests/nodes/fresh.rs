//! N-fresh (server/DESIGN.md 2.13): a fresh point is reached once each group
//! has applied its read index, or ends with no leader known or past its wait.
//!
//! And a client's fresh read (`get.3`, `raft-readindex.4`; spec/READS.md picks
//! 2 to 5, R2): its `SUB` waits at the group's leader for its read index,
//! the apply and a look at the group's folder (spec/DISK.md 2.5), then gets
//! its picture, or an `END` that sends it elsewhere.

use super::subs::{end_msg, sub_msg};
use super::*;

/// A Node with `NAME` open, a follower whose leader known is server 1 on
/// both groups, in term 1.
fn followed() -> T {
    let mut t = T::cluster();
    for g in 0..2 {
        t.peer_leads(g);
    }
    t
}

impl T {
    /// Call 9 on resource 1: the point's number, and the read indexes it
    /// asked, each its group and point, as they went out: a follower's to
    /// its leader, its context the life's tag and the point; a leader's on
    /// its heartbeat to its peers, whose context is Raft's own.
    fn fresh(&mut self) -> (u64, Vec<(u16, u64)>) {
        self.step(NodeIn::Line(LineCall::Fresh { resource: 1 }));
        let point = self.out.line;
        let mut reads = Vec::new();
        for (_, f) in &self.out.frames {
            let read = frame::read(f, frame::CAP).unwrap();
            for m in read.messages().filter(|m| m.verb == frame::APPEND) {
                let Ok(wire::raft::Raft::Append(a)) = wire::raft::read(m.verb, m.flags, m.body, wire::raft::MOST)
                else {
                    panic!("an APPEND that does not read");
                };
                let (Some(c), g) = (a.fields.context, a.fields.head.group) else { continue };
                assert_eq!(g.resource, id());
                let read = if a.fields.kind == Kind::ReadIndex {
                    assert_eq!(&c[..8], &self.peers.life[..]);
                    (g.group, u64::from_le_bytes(c[8..16].try_into().unwrap()))
                } else {
                    (g.group, point)
                };
                if !reads.contains(&read) {
                    reads.push(read);
                }
            }
        }
        (point, reads)
    }

    /// Read index `index` for point `point` of group `g`, as Raft gives it
    /// back: on a follower, its leader's answer; on a leader, its peer's
    /// answer to the last heartbeat that carried one, whose index is the
    /// leader's commit when it was asked, and whose point is the one asked.
    fn read_index(&mut self, g: u16, index: u64, point: u64) {
        let key = T::key(g);
        let v = self.view(key);
        let (from, kind, ctx) = match v.leader {
            Some(l) if !v.leads => (l, Kind::ReadIndex, self.peers.context(point)),
            _ => (self.peers.helper(), Kind::Heartbeat, self.peers.beats[&key].clone()),
        };
        let (id, me) = (self.peers.id(from), self.peers.id(self.peers.me));
        let m = peers::appended(key, (id, me, v.term), index, kind, Some(&ctx));
        self.by_peer(from, &m);
    }

    /// Group `g`'s leader, server 1, commits Raft's own entry after the
    /// copy's last, and the copy applies it.
    fn apply_own(&mut self, g: u16) {
        self.feed(T::key(g), 1, &[&[]], true);
    }

    /// The kind 12 items of a take: each point and whether it was reached.
    pub(super) fn ended(&mut self) -> Vec<(u64, bool)> {
        items(&self.take(1 << 16))
            .into_iter()
            .filter(|i| i.0 == 12)
            .map(|(_, b)| {
                let mut r = wire::Reader::new(&b);
                let point = r.varint().unwrap();
                let state = r.u8().unwrap();
                assert!(r.is_done() && state <= 1, "a kind 12 item of one form: {b:?}");
                (point, state == 0)
            })
            .collect()
    }
}

#[test]
fn n_fresh_a_point_is_reached_once_both_groups_apply_their_read_index() {
    let mut t = followed();
    assert_eq!(t.fresh(), (1, vec![(0, 1), (1, 1)]));
    assert_eq!(t.ended(), []);
    // Group 1's read index is applied already; group 0's is not.
    t.read_index(1, 0, 1);
    t.read_index(0, 2, 1);
    t.apply_own(0);
    assert_eq!(t.ended(), [], "group 0 has applied 1 of 2");
    t.apply_own(0);
    assert!(t.out.wake, "the point's end wakes the main thread");
    assert_eq!(t.ended(), [(1, true)]);
    // The next point is 2, and a read index Raft gives for the point that
    // ended is passed over.
    t.read_index(0, 9, 1);
    assert_eq!(t.fresh().0, 2);
    t.done();
}

#[test]
fn n_fresh_a_group_that_reaches_first_waits_for_the_other() {
    let mut t = followed();
    t.fresh();
    t.read_index(1, 0, 1);
    assert_eq!(t.ended(), [], "group 0 has no read index yet");
    t.read_index(0, 1, 1);
    // A second read index for group 0 is passed over: the first stands.
    t.read_index(0, 0, 1);
    assert_eq!(t.ended(), [], "group 0 waits for index 1");
    t.apply_own(0);
    assert_eq!(t.ended(), [(1, true)]);
    t.done();
}

#[test]
fn n_fresh_a_read_index_names_its_own_group() {
    // Group 1 applying past group 0's read index reaches nothing.
    let mut t = followed();
    t.fresh();
    t.read_index(0, 1, 1);
    t.read_index(1, 0, 1);
    t.apply_own(1);
    t.apply_own(1);
    assert_eq!(t.ended(), []);
    t.apply_own(0);
    assert_eq!(t.ended(), [(1, true)]);
}

#[test]
fn n_fresh_no_leader_known_ends_the_point_at_once() {
    let mut t = T::cluster();
    t.peer_leads(0);
    t.take(1 << 16);
    let (point, reads) = t.fresh();
    assert_eq!((point, reads), (1, vec![]), "no read index asked while group 1 knows no leader");
    assert!(t.out.wake);
    assert_eq!(t.ended(), [(1, false)]);
    // A copy that leads knows a leader: itself.
    t.gain(1, 1);
    assert_eq!(t.fresh(), (2, vec![(0, 2), (1, 2)]));
    t.done();
}

#[test]
fn n_fresh_a_point_past_its_wait_ends_not_reached() {
    let mut t = followed();
    t.tick(100);
    t.fresh();
    t.tick(100 + FRESH_MS - 1);
    assert_eq!(t.ended(), []);
    t.tick(100 + FRESH_MS);
    assert_eq!(t.ended(), [(1, false)]);
    // Its read index, late, is passed over.
    t.read_index(0, 0, 1);
    t.read_index(1, 0, 1);
    assert_eq!(t.ended(), []);
    t.done();
}

#[test]
fn n_fresh_a_point_before_the_first_tick_is_timed_from_it() {
    let mut t = followed();
    t.fresh();
    t.tick(1000);
    t.tick(1000 + FRESH_MS - 1);
    assert_eq!(t.ended(), [], "timed from the first tick, not from 0");
    t.tick(1000 + FRESH_MS);
    assert_eq!(t.ended(), [(1, false)]);
}

#[test]
fn n_fresh_a_close_drops_its_points_with_no_item() {
    let mut t = followed();
    t.fresh();
    t.step(NodeIn::Line(LineCall::Close { resource: 1 }));
    t.tick(1000);
    t.tick(1000 + FRESH_MS);
    assert_eq!(t.ended(), []);
    t.done();
}

#[test]
fn n_fresh_a_close_drops_a_point_ended_but_not_yet_taken() {
    // A point that ended before the close, its item not yet gathered, goes
    // with the close too (SHAPES 10.3, kind 12).
    let mut t = T::cluster();
    t.peer_leads(0);
    assert_eq!(t.fresh(), (1, vec![]), "group 1 knows no leader: the point ends at once");
    t.step(NodeIn::Line(LineCall::Close { resource: 1 }));
    assert_eq!(t.ended(), []);
    t.done();
}

#[test]
fn n_fresh_a_point_on_a_leader_is_reached() {
    // A copy that leads both groups asks its own read index and a look at
    // each group's folder, and is reached once Raft gives the one and the
    // journal the other (spec/DISK.md 2.5).
    let mut t = T::cluster();
    t.gain(0, 1);
    t.gain(1, 1);
    assert_eq!(t.fresh(), (1, vec![(0, 1), (1, 1)]));
    assert_eq!(t.out.looks, [0, 1].map(|group| tape::Group { resource: id(), group }));
    t.read_index(0, 0, 1);
    t.read_index(1, 0, 1);
    assert_eq!(t.ended(), [], "no look passed yet");
    t.looked();
    assert_eq!(t.ended(), [(1, true)]);
    t.done();
}

/// What Node says to a peer about a read speaks for its folder, so it waits
/// for a look asked after the ask came (spec/DISK.md 2.5): a leader's read
/// index, and a follower's word that its leader still leads.
#[test]
fn n_fresh_a_word_to_a_peer_about_a_read_waits_for_a_look() {
    let words = |t: &T| {
        let mut out = Vec::new();
        for (_, f) in &t.out.frames {
            for m in frame::read(f, frame::CAP).unwrap().messages() {
                if let Ok(wire::raft::Raft::Appended(a)) = wire::raft::read(m.verb, m.flags, m.body, wire::raft::MOST) {
                    out.extend(a.context.map(|_| a.kind));
                }
            }
        }
        out
    };
    let ctx = [9; 16];
    let ask = |t: &T, from: u32, kind| {
        let term = t.node.copies().find(|c| c.0 == T::key(0)).unwrap().1.term;
        let head = peers::head(T::key(0), t.peers.id(from), t.peers.me_id(), term);
        let a = wire::raft::AppendHead { head, prev_term: 0, prev_index: 0, commit: 0, kind, context: Some(&ctx) };
        let mut m = Vec::new();
        let at = wire::raft::begin_append(&mut m, &a, 0);
        wire::raft::end_append(&mut m, at, &a).unwrap();
        m
    };
    // A leader, asked by a follower: its peers say it leads, and still it
    // says nothing before the look.
    let mut t = T::cluster();
    t.gain(0, 1);
    let from = t.peers.helper();
    let m = ask(&t, from, Kind::ReadIndex);
    t.by_peer(from, &m);
    assert_eq!(t.out.looks, [tape::Group { resource: id(), group: 0 }]);
    t.read_index(0, 0, 0);
    assert_eq!(words(&t), [], "no look passed yet");
    t.looked();
    assert_eq!(words(&t), [Kind::ReadIndex]);
    t.done();
    // A follower, asked by its leader's heartbeat.
    let mut t = followed();
    let m = ask(&t, 1, Kind::Heartbeat);
    t.by_peer(1, &m);
    assert_eq!(t.out.looks, [tape::Group { resource: id(), group: 0 }]);
    assert_eq!(words(&t), [], "no look passed yet");
    t.looked();
    assert_eq!(words(&t), [Kind::Heartbeat]);
    t.done();
}

#[cfg(feature = "switch")]
#[test]
fn n_dir_lease_8_read_off_bites() {
    bites("dir-lease.8/read", "nodes::fresh::n_fresh_a_word_to_a_peer_about_a_read_waits_for_a_look");
    bites("dir-lease.8/read", "nodes::fresh::n_fresh_a_point_on_a_leader_is_reached");
    bites("dir-lease.8/read", "nodes::fresh::n_fresh_a_client_s_read_waits_for_a_look");
}

#[test]
fn n_fresh_kind_12_comes_after_the_notices_of_its_entries() {
    // An entry with a batch applied in the step that reaches the point: its
    // notices go up in the same take, before kind 12. This take turns
    // listening on, so its rows go up to read again, as kind 8, in place of
    // the notices (SHAPES 10.3), and before kind 12 too.
    let mut t = followed();
    t.step(NodeIn::Line(LineCall::Listen { resource: 1, on: true, fields: &[0] }));
    t.fresh();
    // Group 0's read index is its write's entry, after the gain's own.
    t.read_index(0, 2, 1);
    t.read_index(1, 0, 1);
    t.gain(0, 2);
    t.client(9);
    assert_eq!(t.send(9, &[w(1, 0, 1)]), []);
    t.commits(0);
    let kinds: Vec<u8> =
        items(&t.take(1 << 16)).iter().map(|i| i.0).filter(|k| (7..=8).contains(k) || *k == 12).collect();
    assert_eq!(kinds, [8, 12]);
}

#[test]
fn n_fresh_the_tape_holds_the_call_and_the_read_index() {
    let mut t = followed();
    t.fresh();
    t.read_index(0, 3, 1);
    let read = tape::read(&t.tape.buf).unwrap();
    let events: Vec<_> = read.iter().collect();
    let at = events.iter().position(|e| matches!(e, tape::Event::Fresh { resource: 1 })).expect("the call");
    // The read index comes back in its leader's frame, on the tape as that
    // frame, the last input.
    let frame = |e: &&tape::Event<'_>| matches!(e, tape::Event::Frame { link, .. } if *link == peers::LINK + 1);
    assert_eq!(events[at..].iter().filter(frame).count(), 1, "{events:?}");
    t.done();
}

#[test]
fn n_fresh_of_a_resource_not_open_panics_after_its_record() {
    let mut t = T::new();
    let r = catch_unwind(AssertUnwindSafe(|| {
        t.node.step(NodeIn::Line(LineCall::Fresh { resource: 4 }), &mut t.tape, &mut t.out);
    }));
    assert!(r.is_err());
    let events: Vec<_> = tape::read(&t.tape.buf).unwrap().iter().collect();
    assert!(matches!(events.last(), Some(tape::Event::Fresh { resource: 4 })));
}

/// A one-time read, sub `sub`, of `part`'s row in group `g`; fresh with
/// `flag`.
fn read_of(sub: u64, g: u16, part: &str, flag: u8) -> Vec<u8> {
    let mut m = sub_msg(sub, id(), wire::flow::ONE_READ, wire::flow::STATE, g, &[], Some(part));
    m[1] = flag;
    m
}

fn fresh_of(sub: u64, g: u16) -> Vec<u8> {
    read_of(sub, g, &part(g), wire::flow::FRESH)
}

impl T {
    /// What the last step sent link `link` of its reads: each picture's sub
    /// number, its place in its last slot and its count of rows, and each
    /// `END`'s sub number, code and address.
    fn reads(&self, link: u32) -> Vec<String> {
        let mut keys = Keys::new();
        let mut out = Vec::new();
        for (_, f) in self.out.frames.iter().filter(|f| f.0 == link) {
            for m in frame::read(f, frame::CAP).unwrap().messages() {
                out.push(if m.verb == SNAP {
                    let s = wire::flow::snap(m.flags, m.body, &mut keys).unwrap();
                    let at = s.place.unwrap().max_by_key(|p| p.1.seq()).unwrap().1.seq();
                    format!("picture {} at {at}, {} rows", s.sub, s.rows.count())
                } else {
                    let e = wire::flow::end(m.flags, m.body).unwrap();
                    let code = [(MOVED, "moved"), (RETRY, "retry"), (code::END, "end")];
                    let code = code.iter().find(|c| c.0 == e.code).unwrap().1;
                    format!("{code} {} {}", e.sub, e.moved_to.unwrap_or("")).trim_end().into()
                });
            }
        }
        out
    }

    /// The read indexes the last step asked a leader's peers, each group's
    /// context's number: a beat's context is Raft's, so its count alone.
    fn beats(&self, g: u16) -> usize {
        let mut n = 0;
        for (_, f) in self.out.frames.iter().filter(|f| f.0 > 100) {
            for m in frame::read(f, frame::CAP).unwrap().messages().filter(|m| m.verb == frame::APPEND) {
                let Ok(wire::raft::Raft::Append(a)) = wire::raft::read(m.verb, m.flags, m.body, wire::raft::MOST)
                else {
                    panic!("an APPEND that does not read");
                };
                n += usize::from(a.fields.context.is_some() && a.fields.head.group.group == g);
            }
        }
        n
    }

    /// This copy leads both groups, and client 9's write to group 0 is
    /// committed by the two peers' disks and not yet by this one's: it is
    /// not applied here.
    fn ahead() -> T {
        let mut t = T::cluster();
        t.gain(0, 1);
        t.gain(1, 1);
        t.client(9);
        t.commit(9, &part(0), 1);
        t.frame(9, &framed(&W { part: part(0), ..w(2, 0, 2).plain() }.bytes(), 1));
        let key = T::key(0);
        let (index, _) = t.peers.last(key);
        let (term, own) = (t.view(key).term, t.peers.me);
        let me = t.peers.id(own);
        for n in (0..3).filter(|&n| n != own) {
            let from = t.peers.id(n);
            t.by_peer(n, &peers::appended(key, (from, me, term), index, Kind::Entries, None));
        }
        assert!(t.view(key).commit == index && t.view(key).applied < index, "committed, and not applied here");
        t
    }
}

#[test]
fn n_fresh_a_client_s_read_waits_for_its_index_and_the_apply() {
    let mut t = T::ahead();
    t.frame(9, &framed(&read_of(1, 0, &part(0), 0), 1));
    assert_eq!(t.reads(9), ["picture 1 at 1, 1 rows", "end 1"], "a plain read is served at once, as the fold is");
    t.frame(9, &framed(&fresh_of(2, 0), 1));
    assert_eq!(t.reads(9), [""; 0], "it waits for its read index");
    t.looked();
    t.read_index(0, 0, 0);
    assert_eq!(t.reads(9), [""; 0], "it waits for the apply");
    t.durable();
    // The write's own answer went at its commit.
    assert_eq!(t.reads(9), ["picture 2 at 2, 1 rows", "end 2"]);
    // With all applied and the look passed, its read index lets it go.
    t.frame(9, &framed(&fresh_of(3, 0), 1));
    t.looked();
    assert_eq!(t.reads(9), [""; 0]);
    t.read_index(0, 0, 0);
    assert_eq!(t.reads(9), ["picture 3 at 2, 1 rows", "end 3"]);
    t.done();
}

/// Its server's folder may be another's by the time it is asked, so a
/// client's read waits for a look at its group's hold that began after it
/// came (spec/DISK.md 2.5): with its read index given and all applied, the
/// look alone lets it go, and one asked while a look is out waits for its
/// own.
#[test]
fn n_fresh_a_client_s_read_waits_for_a_look() {
    let mut t = T::ahead();
    t.durable();
    t.frame(9, &framed(&fresh_of(1, 0), 1));
    assert_eq!(t.out.looks, [tape::Group { resource: id(), group: 0 }]);
    t.read_index(0, 0, 0);
    assert_eq!(t.reads(9), [""; 0], "no look passed yet");
    t.frame(9, &framed(&[fresh_of(2, 0), fresh_of(3, 1)].concat(), 1));
    assert_eq!(t.out.looks, [0, 1].map(|group| tape::Group { resource: id(), group }), "a look of its own");
    t.looked();
    assert_eq!(t.reads(9), ["picture 1 at 2, 1 rows", "end 1"], "the first look answers what asked it");
    t.read_index(0, 0, 0);
    t.read_index(1, 0, 0);
    assert_eq!(t.reads(9), [""; 0]);
    t.looked();
    assert_eq!(t.reads(9), ["picture 2 at 2, 1 rows", "end 2", "picture 3 at 0, 0 rows", "end 3"]);
    t.done();
}

/// A table lost while a client's fresh read waits, for its look or for the
/// table to be held again (spec/DISK.md 2.6): the read goes to the server
/// that holds it now, or, with none known, ends `retry`, and what its read
/// index or a mark says after sends nothing.
#[test]
fn n_fresh_a_read_of_a_table_lost_goes_to_its_holder() {
    for (address, said) in [("peer:7", "moved"), ("", "retry")] {
        let mut t = T::ahead();
        let ends = |n: u64| format!("{said} {n} {address}").trim_end().to_string();
        t.frame(9, &framed(&[fresh_of(1, 0), fresh_of(2, 1)].concat(), 1));
        t.step(NodeIn::Hand(tape::Hand::Holder { resource: 1, address }));
        assert_eq!(t.reads(9), [ends(1), ends(2)]);
        t.looked();
        assert_eq!(t.reads(9), [""; 0], "nothing more of them");
        t.frame(9, &framed(&fresh_of(3, 0), 1));
        assert_eq!(t.reads(9), [ends(3)], "one that comes while it is lost");
        t.done();
    }
}

#[test]
fn n_fresh_reads_of_one_step_share_a_read_index() {
    let mut t = T::ahead();
    t.client(8);
    t.frame(9, &framed(&[fresh_of(1, 0), fresh_of(2, 1), fresh_of(3, 0)].concat(), 1));
    assert_eq!((t.beats(0), t.beats(1)), (2, 2), "one beat to each peer a group");
    assert_eq!(t.out.looks.len(), 2, "and one look a group");
    t.frame(8, &framed(&fresh_of(1, 0), 1));
    t.looked();
    t.looked();
    t.read_index(0, 0, 0);
    t.read_index(1, 0, 0);
    assert_eq!(t.reads(9), ["picture 2 at 0, 0 rows", "end 2"]);
    t.durable();
    let served = |t: &T, link| t.reads(link).iter().filter(|r| r.starts_with("picture")).count();
    assert_eq!((served(&t, 9), served(&t, 8)), (2, 1), "a later step's index answers the earlier steps' too");
    t.done();
}

#[test]
fn n_fresh_a_copy_that_does_not_lead_sends_a_client_on() {
    let mut t = T::cluster();
    t.peer_leads(0);
    t.client(9);
    t.frame(9, &framed(&[fresh_of(1, 0), fresh_of(2, 1)].concat(), 1));
    assert_eq!(t.reads(9), ["moved 1 peer:2", "retry 2"], "server 1 leads group 0; no one group 1");
    // One of a resource not open waits for the store's word on it.
    let mut other = sub_msg(3, [5; 16], wire::flow::ONE_READ, wire::flow::STATE, 0, &[], Some("a"));
    other[1] = wire::flow::FRESH;
    t.frame(9, &framed(&other, 1));
    assert_eq!(t.store_says(false, |t| t.reads(9)), ["retry 3"]);
    t.done();
}

#[test]
fn n_fresh_a_read_whose_lead_is_lost_ends_retry() {
    let mut t = T::ahead();
    t.frame(9, &framed(&[fresh_of(1, 0), fresh_of(2, 1)].concat(), 1));
    t.unseat(T::key(0));
    assert_eq!(t.reads(9).iter().filter(|r| *r == "retry 1").count(), 1);
    t.durable();
    t.gain(0, 3);
    assert_eq!(t.reads(9), [""; 0], "nothing more of it");
    // The other group's lead stands, and so does its read.
    t.looked();
    t.read_index(1, 0, 0);
    assert_eq!(t.reads(9), ["picture 2 at 0, 0 rows", "end 2"]);
    t.done();
}

#[test]
fn n_fresh_a_read_past_its_wait_and_one_at_a_close_end_retry() {
    let mut t = T::ahead();
    t.tick(100);
    t.frame(9, &framed(&fresh_of(1, 1), 1));
    let at = |t: &mut T, ms: u64| t.step(NodeIn::Tick { steady_ns: ms * 1_000_000, wall_ms: ms });
    at(&mut t, 100 + FRESH_MS - 1);
    assert_eq!(t.reads(9), [""; 0]);
    at(&mut t, 100 + FRESH_MS);
    assert_eq!(t.reads(9), ["retry 1"]);
    t.frame(9, &framed(&fresh_of(2, 1), 1));
    t.step(NodeIn::Line(LineCall::Close { resource: 1 }));
    assert_eq!(t.reads(9), ["retry 2"], "no client is left to wait");
    t.done();
}

#[test]
fn n_fresh_a_read_its_client_let_go_of_sends_nothing() {
    // Its `END`, a plain read on its number, and its link's end.
    let mut t = T::ahead();
    t.frame(9, &framed(&fresh_of(1, 1), 1));
    t.frame(9, &framed(&end_msg(1), 1));
    t.read_index(1, 0, 0);
    assert_eq!(t.reads(9), [""; 0]);
    t.frame(9, &framed(&fresh_of(2, 1), 1));
    t.frame(9, &framed(&read_of(2, 0, &part(0), 0), 1));
    assert_eq!(t.reads(9), ["picture 2 at 1, 1 rows", "end 2"]);
    t.read_index(1, 0, 0);
    assert_eq!(t.reads(9), [""; 0]);
    // A fresh read on the number of a live link ends the link's.
    t.frame(9, &framed(&sub_msg(3, id(), wire::flow::WHOLE, wire::flow::STATE, 0, &[], None), 1));
    assert_eq!(t.reads(9), ["picture 3 at 1, 1 rows"]);
    t.frame(9, &framed(&fresh_of(3, 1), 1));
    t.durable();
    assert_eq!(t.reads(9), [""; 0], "the write applied goes to no one");
    t.frame(9, &framed(&fresh_of(4, 0), 1));
    t.step(NodeIn::LinkDown { link: 9 });
    t.client(9);
    t.read_index(0, 0, 0);
    assert_eq!(t.reads(9), [""; 0]);
    t.done();
}

/// `raft-readindex.4` off: served at the read state, from a fold short of
/// the index.
#[cfg(feature = "switch")]
#[test]
fn n_fresh_raft_readindex_4_off_bites() {
    bites_saying(
        "raft-readindex.4",
        "nodes::fresh::n_fresh_a_client_s_read_waits_for_its_index_and_the_apply",
        "it waits for the apply",
    );
}
