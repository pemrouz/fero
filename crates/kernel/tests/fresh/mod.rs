//! Fresh reads of groups on threads of their own: a point's halves (forms 6
//! and 11, server/DESIGN.md 2.13), and a client's fresh `SUB`, which waits on
//! its group's thread alone (spec/READS.md pick 4).

use super::*;

impl T {
    /// Read index `index` for point `point` of group `g` of `ORDERS`, as its
    /// leader, server 1, answers this follower.
    pub fn read_index(&mut self, g: u16, index: u64, point: u64) {
        let key = key_of(ORDERS, g);
        let v = self.view(key);
        let ctx = self.peers.context(point);
        let (from, me) = (self.peers.id(1), self.peers.me_id());
        let m = peers::appended(key, (from, me, v.term), index, Kind::ReadIndex, Some(&ctx));
        self.by_peer(1, &m);
    }

    /// The kind 12 items a gather gives: each point and whether it was
    /// reached.
    fn fresh_ended(&mut self) -> Vec<(u64, bool)> {
        items(&self.gather().0)
            .into_iter()
            .filter(|i| i.0 == FRESH)
            .map(|(_, b)| {
                let mut r = wire::Reader::new(&b);
                (r.varint().unwrap(), r.u8().unwrap() == 0)
            })
            .collect()
    }
}

/// Forms 11 and 6: each thread asks its own group's read index; group 1's
/// thread hands its half to the home thread, which gives the one kind 12,
/// reached only when both halves are.
#[test]
fn forms_6_and_11_a_fresh_point_s_halves_and_one_kind_12() {
    let (a, b) = two();
    let mut w = World { ts: vec![a, b], shared: false };
    w.ts[0].follows(ORDERS, 0, 1);
    w.ts[1].follows(ORDERS, 1, 1);
    w.carry();
    let fresh = Hand::Fresh { resource: ORDERS_NO, point: 1 };
    w.ts[0].form(&fresh);
    w.ts[1].form(&fresh);
    // Group 1 reaches first: its half goes home; nothing ends yet.
    w.ts[1].read_index(1, 0, 1);
    let half = w.ts[1].handed();
    assert_eq!(half.len(), 1);
    assert_eq!(half[0].0, HandTo::Group { resource: ORDERS_NO, group: 0 });
    assert_eq!(half[0].1[0], 6);
    w.ts[0].hand(&half[0].1);
    assert_eq!(w.ts[0].fresh_ended(), [], "group 0 has not reached");
    w.ts[0].read_index(0, 1, 1);
    w.ts[0].feed(key_of(ORDERS, 0), 1, &[&[]], true);
    assert_eq!(w.ts[0].fresh_ended(), [(1, true)], "both halves reached");
    assert_eq!(w.ts[1].fresh_ended(), [], "group 1's thread gives no kind 12");
    // Point 2: group 1 knows no leader, so its half ends at once.
    w.ts[1].vote_in(key_of(ORDERS, 1), 2);
    let fresh = Hand::Fresh { resource: ORDERS_NO, point: 2 };
    w.ts[0].form(&fresh);
    w.ts[1].form(&fresh);
    w.ts[0].read_index(0, 1, 2);
    assert_eq!(w.ts[0].fresh_ended(), [], "group 1's half has not come");
    w.carry();
    assert_eq!(w.ts[0].fresh_ended(), [(2, false)], "one half ended first: not reached");
    w.done();
}

/// The home thread keeps a fresh point's halves with its resource's
/// number, and a close drops them with its points.
#[test]
fn a_close_drops_a_fresh_point_s_halves() {
    let (mut a, _) = two();
    a.form(&Hand::Fresh { resource: ORDERS_NO, point: 1 });
    assert_eq!(a.node.halves(), 1, "group 0's half, ended at once with no leader known, waits for group 1's");
    a.form(&Hand::Close { resource: ORDERS_NO });
    assert_eq!(a.node.halves(), 0, "the close drops it");
    assert_eq!(a.fresh_ended(), []);
    a.done();
}

/// Forms 5 and 6 behind the rows they speak of (spec/SHELL.md 2.15): group
/// 1's thread applies a change and with it reaches a point, and is opened
/// again over its rows. Neither half goes home before the gather that takes
/// the change, since the main thread reads these rows as of it; with
/// nothing waiting to be gathered a half goes at once. Handed both at once,
/// a take that gathered the home thread alone would say "reached" or "open"
/// while a read of group 1's rows missed them.
#[test]
fn a_half_waits_for_the_gather_of_the_rows_it_speaks_of() {
    let (_, mut leads) = two();
    leads.gain(ORDERS, 1);
    leads.client(LINK);
    leads.send(LINK, &write(1, ORDERS, &[&part(1), "r"], 5, 1));
    let batch = leads.peers.pending.last().expect("the write's batch").2.clone();
    let (_, mut b) = two();
    b.follows(ORDERS, 1, 1);
    b.gather();
    b.handed();
    let of = |t: &mut T, form: u8| t.handed().iter().filter(|h| h.1[0] == form).count();
    b.form(&Hand::Fresh { resource: ORDERS_NO, point: 1 });
    b.read_index(1, 1, 1);
    b.feed(key_of(ORDERS, 1), 1, &[&batch], true);
    assert_eq!(b.view(key_of(ORDERS, 1)).applied, 1, "the point's index is applied");
    b.tick(2);
    assert_eq!(of(&mut b, 6), 0, "the change waits for a gather, and the half with it");
    b.ahead();
    assert_eq!(of(&mut b, 6), 0, "and for form 25, which says the main thread has it");
    b.form(&Hand::Taken);
    assert_eq!(of(&mut b, 6), 1, "the take of the change hands the half");
    b.form(&Hand::Fresh { resource: ORDERS_NO, point: 2 });
    b.read_index(1, 1, 2);
    assert_eq!(of(&mut b, 6), 1, "nothing waits: at once");

    b.reopen(ORDERS_NO, 1, ORDERS);
    assert_eq!(b.view(key_of(ORDERS, 1)).applied, 1, "opened again over its row");
    assert_eq!(of(&mut b, 5), 0, "the row restored waits for a gather");
    b.gather();
    assert_eq!(of(&mut b, 5), 1);
    b.done();
}

/// A client's fresh read (spec/READS.md pick 4, R3) waits on its group's
/// thread alone, with no number of the hub's and no form 6; the main
/// thread's point asked beside it has a number of its own, so each gets its
/// own end. Form 9 lets a waiting one go.
#[test]
fn a_fresh_read_waits_on_its_group_s_thread_beside_a_point() {
    let (_, mut b) = two();
    b.gain(ORDERS, 1);
    b.client(LINK);
    let fresh = |sub| {
        let (mut m, p) = (Vec::new(), part(1));
        let (one, state) = (wire::flow::ONE_READ, wire::flow::STATE);
        wire::flow::put_sub(&mut m, sub, &id(ORDERS), one, state, 1, &[], Some(&[Step::Text(&p)])).unwrap();
        m[1] = wire::flow::FRESH;
        m
    };
    let answered = |b: &mut T| {
        let (key, helper) = (key_of(ORDERS, 1), b.peers.helper());
        let (from, me, term) = (b.peers.id(helper), b.peers.me_id(), b.view(key).term);
        let ctx = b.peers.beats[&key].clone();
        b.by_peer(helper, &peers::appended(key, (from, me, term), 0, Kind::Heartbeat, Some(&ctx)));
    };
    b.handed();
    b.send(LINK, &fresh(5));
    let looks = [tape::Group { resource: id(ORDERS), group: 1 }];
    assert_eq!(b.out.looks, looks, "this thread's own look (spec/DISK.md 2.5)");
    b.form(&Hand::Fresh { resource: ORDERS_NO, point: 1 });
    assert_eq!(b.out.looks, looks);
    b.looked();
    b.looked();
    assert_eq!((b.verbs(LINK), b.handed().len()), (vec![], 0));
    answered(&mut b);
    assert_eq!(b.verbs(LINK), [SNAP, END]);
    let half = b.handed();
    assert_eq!((half.len(), half[0].1[0]), (1, 6), "the point's half, and none of the read's");
    b.send(LINK, &fresh(6));
    b.form(&Hand::Dropped { link: LINK, sub: 6 });
    b.looked();
    answered(&mut b);
    assert_eq!(b.verbs(LINK), []);
    b.done();
}
