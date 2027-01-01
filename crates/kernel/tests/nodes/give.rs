//! N-give (spec/DISK.md 2.14): a table this server leads alone is handed over
//! to another start of its root, which asks for it on the link between the
//! two. No ask is cut off, and nothing that reads its rows here ends.

use kernel::opens::{GIVE, KEEP};
use wire::tape::Hand;

use super::call::{call, int, root_call, Up};
use super::follow::{follows, Follower};
use super::lost::ends;
use super::machines::hello_on;
use super::saves::{among, lone};
use super::subs::sub_msg;
use super::*;

const B: &str = "10.0.0.2:4000";
const C: &str = "10.0.0.3:4000";

/// The table's holder `h`, and the start that follows it, `f`, each with its
/// link 9 to the other up and the rows of the first 20 asks read.
pub(super) struct Pair {
    pub(super) h: T,
    pub(super) f: Follower,
    pub(super) x: [u8; 16],
}

impl Pair {
    pub(super) fn new() -> Pair {
        let (x, mut h) = lone();
        h.named = x;
        h.held();
        // Of one root, so of one Raft id.
        let mut f = Follower::on(among(x, &[Member { peer: h.peers.me_id(), ..MEMBERS[1] }]), x);
        f.piece(&h.peers.journal.values().cloned().collect::<Vec<_>>(), Ends::Now);
        f.opened();
        for (t, address) in [(&mut h, C), (&mut f.t, B)] {
            assert_eq!(t.step(NodeIn::LinkUp { link: 9, hello: &hello_on(name_hash("shop", address), OPTS.disk) }), []);
        }
        Pair { h, f, x }
    }

    /// The follower's `io` says that it should hold the table: its ask reaches
    /// the holder.
    fn wants(&mut self) {
        self.f.t.step(NodeIn::Hand(Hand::Wants { resource: 1 }));
        let frames = self.f.t.out.frames.clone();
        assert_eq!(frames.len(), 1, "one frame, for both groups");
        assert_eq!((frames[0].0, self.h.frame(9, &frames[0].1)), (9, vec![]));
        assert_eq!(self.h.out.frames, []);
    }

    /// One frame of `messages` on link 1: what each ask answered at once was
    /// told.
    fn asks(&mut self, messages: &[u8]) -> Vec<(u64, u8)> {
        assert_eq!(self.h.frame(1, &framed(messages, 1)), []);
        self.told()
    }

    /// The asks the holder's last step answered, and how.
    fn told(&self) -> Vec<(u64, u8)> {
        self.h.ends().iter().map(|e| (e.ask, e.code)).collect()
    }

    /// The asks answered once all the holder wrote is flushed.
    fn flushed(&mut self) -> Vec<(u64, u8)> {
        self.h.durable();
        self.told()
    }

    /// Write `ask` of link 1 to group 0, its number its ask's: its answer's
    /// code, if need be once it is flushed.
    fn write(&mut self, ask: u64) -> u8 {
        let at_once = self.asks(&W { resource: self.x, stream: 7, before: 0, ..w(ask, 0, ask) }.bytes());
        let said = if at_once.is_empty() { self.flushed() } else { at_once };
        assert_eq!((said.len(), said[0].0), (1, ask));
        said[0].1
    }

    /// The forms of the store asks the holder made since the last look, and
    /// how many copies it has.
    fn gave(&mut self) -> (Vec<u8>, usize) {
        let forms = self.h.stores.drain(..).map(|s| s.form).collect();
        (forms, self.h.node.copies().count())
    }

    /// Call `ask` of link 1, number `number` of its stream: refused by `code`,
    /// or taken.
    fn calls(&mut self, ask: u64, number: u64, code: Option<u8>) {
        assert_eq!(self.asks(&call(ask, 0, number)), Vec::from_iter(code.map(|code| (ask, code))));
    }
}

/// While a call runs no other is taken, and writes go on; once it has ended
/// writes wait too; and once all is flushed and answered the table is let go.
/// What reads it here goes on, a client's subscription and the table's own
/// root call, and so they do as the next holder comes and is followed.
#[test]
fn n_give_a_table_is_handed_over_and_nothing_is_cut_off() {
    let mut p = Pair::new();
    p.h.frame(1, &framed(&sub_msg(7, p.x, wire::flow::WHOLE, wire::flow::STATE, 0, &[], None), 1));
    assert_eq!(p.asks(&root_call(20, NAME, 9)), []);
    p.calls(21, 5, None);
    assert_eq!(p.flushed(), []);
    assert_eq!(p.h.ups().len(), 2);
    p.gave();
    p.wants();
    p.calls(22, 6, Some(RETRY));
    assert_eq!(p.write(23), DONE);
    p.h.over(0, (1, 21), (DONE, &int(1)), &[1]);
    assert_eq!(p.told(), [], "its end waits for the flush");
    let soon = A { retry: Some(kernel::COMING_MS), ..a(1, 24, RETRY) }.hints([0, 0]).sent();
    assert_eq!(p.h.send(1, &[W { resource: p.x, ..w(24, 0, 24) }]), [soon]);
    assert_eq!(p.gave(), (vec![], 2));
    assert_eq!(p.flushed(), [(21, DONE)]);
    assert_eq!(p.gave(), (vec![GIVE], 0), "as its last answer goes");
    p.calls(25, 6, Some(RETRY));
    assert_eq!(p.write(26), RETRY);

    p.h.step(NodeIn::Hand(Hand::Holder { resource: 1, address: C }));
    p.h.step(NodeIn::Store { resource: 1, form: KEEP, id: p.x });
    p.h.step(follows(C));
    assert_eq!(
        (p.gave().0, ends(&p.h, 1), p.h.ups()),
        (vec![], vec![], vec![Up::Kind(3); 2]),
        "each group's lead, and no more"
    );
    assert_eq!(p.write(27), MOVED);
    p.h.done();
    p.f.t.done();
}

/// A call that does not end keeps the table here: after an election timeout
/// every ask is taken again, and the one who wants it may ask once more.
#[cfg(feature = "switch")]
#[test]
fn n_dir_lease_7_give_off_bites() {
    bites("dir-lease.7/give", "nodes::give::n_give_a_table_is_handed_over_and_nothing_is_cut_off");
}

#[test]
fn n_give_a_holder_that_is_not_done_in_time_keeps_the_table() {
    let mut p = Pair::new();
    p.calls(21, 5, None);
    p.h.durable();
    p.h.ups();
    p.gave();
    let now = 1_000;
    p.h.tick(now);
    p.wants();
    p.h.tick(now + ELECTION_MS - 1);
    p.calls(22, 6, Some(RETRY));
    p.h.tick(now + ELECTION_MS);
    p.calls(23, 6, None);
    p.h.durable();
    for ask in [21, 23] {
        p.h.over(0, (1, ask), (DONE, &int(1)), &[1]);
        p.h.durable();
    }
    assert_eq!((p.write(24), p.gave()), (DONE, (vec![], 2)));
    p.wants();
    assert_eq!(p.gave(), (vec![GIVE], 0), "with nothing under way, at once");
    p.h.done();
}

/// A table given whose next holder's lines do not read is lost after all: the
/// root call that went on is `unknown`, and the main thread ends its run.
#[test]
fn n_give_a_table_given_and_then_broken_is_lost() {
    let mut p = Pair::new();
    assert_eq!(p.asks(&root_call(20, NAME, 9)), []);
    p.wants();
    assert_eq!(p.h.ups().len(), 3);
    p.h.step(NodeIn::Hand(Hand::Holder { resource: 1, address: "" }));
    assert_eq!((p.told(), p.h.ups()), (vec![(20, UNKNOWN)], vec![Up::Kind(15)]));
    assert_eq!(p.write(21), NO_LEADER);
    p.h.done();
}

/// A table with another voter is not handed over, nor is one asked for by a
/// member, whose link closes: no member asks yet.
#[test]
fn n_give_a_table_another_server_votes_on_is_kept() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.client(1);
    let asks = |t: &T, link: u32| {
        let mut out = Vec::new();
        let (from, to) =
            if link == 9 { (t.peers.me_id(), t.peers.me_id()) } else { (MEMBERS[1].peer, t.peers.me_id()) };
        let group = tape::Group { resource: id(), group: 0 };
        let head = wire::raft::Head { group, incarnation: 0, from, to, term: 0 };
        wire::raft_heal::put(&mut out, &wire::raft_heal::Message { head, verb: wire::raft_heal::Verb::Transfer })
            .unwrap();
        framed(&out, 1)
    };
    assert_eq!(t.step(NodeIn::LinkUp { link: 9, hello: &hello_on(name_hash("shop", C), OPTS.disk) }), []);
    t.stores.clear();
    assert_eq!(t.frame(9, &asks(&t, 9)), []);
    assert_eq!(t.messages(1, &call(1, 0, 1)), []);
    assert_eq!((t.place(0), t.stores.len()), (vec![], 0));
    t.member(2, MEMBERS[1].id);
    assert_eq!(t.frame(2, &asks(&t, 2)), [(2, BAD_SHAPE)]);
    t.done();
}

/// A fresh point whose read index the last holder let go with the table is
/// asked of the next one: another start, or this server once it leads.
#[test]
fn n_give_a_fresh_point_outlives_the_holder_it_asked() {
    for taken in [false, true] {
        let mut p = Pair::new();
        let f = &mut p.f.t;
        f.step(NodeIn::Line(LineCall::Fresh { resource: 1 }));
        let asked = f.out.frames.clone();
        assert_eq!((asked.len(), asked[0].0), (1, 9));
        if taken {
            p.f.piece(&[], Ends::Last);
            let f = &mut p.f.t;
            // Each group's vote, its first entry, and the looks.
            for _ in 0..3 {
                f.durable();
            }
            for _ in 0..3 {
                f.looked();
            }
            assert_eq!(f.ended(), [(1, true)]);
        } else {
            f.step(NodeIn::LinkUp { link: 10, hello: &hello_on(name_hash("shop", C), OPTS.disk) });
            f.step(follows(C));
            assert_eq!(f.out.frames, [(10, asked[0].1.clone())]);
        }
        p.f.t.done();
    }
}
