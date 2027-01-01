//! N-follow (spec/DISK.md 2.13): a table another server start holds, whose
//! restore here reads the holder's log as it grows. Its rows are served
//! from the first piece that has all there was; every ask goes to the
//! holder, the app's own on a link between the two; and the last piece ends
//! the restore as any other's.

use alloc::collections::BTreeMap;

use kernel::opens::KEEP;
use wire::tape::Hand;

use super::lost::ends;
use super::machines::{health, hello_on};
use super::saves::{after, among, founded, life, lone, ringed, save};
use super::shape::{opened, WORDS};
use super::subs::sub_msg;
use super::*;
use crate::common::saves;

const B: &str = "10.0.0.2:4000";
const C: &str = "10.0.0.3:4000";

/// Server 1 in a new life that follows a table at `B`: the table's id, and
/// the number its restore's next row has.
pub(super) struct Follower {
    pub(super) t: T,
    x: [u8; 16],
    next: u64,
}

impl Follower {
    /// The table `x` opened, its restore told whose log it reads.
    fn new(x: [u8; 16]) -> Follower {
        Follower::on(after(x), x)
    }

    pub(super) fn on(t: T, x: [u8; 16]) -> Follower {
        Follower::open_as(t, x, IN_GROUPS)
    }

    /// The same, its open's options `options`.
    fn open_as(mut t: T, x: [u8; 16], options: &[u8]) -> Follower {
        assert_eq!(t.open_as(NAME, options), 1);
        t.step(follows(B));
        t.named = x;
        Follower { t, x, next: 1 }
    }

    /// The next piece of the restore: `rows`, and what comes after it.
    pub(super) fn piece(&mut self, rows: &[Row], end: Ends) {
        let mut rows = rows.to_vec();
        for (row, chain) in rows.iter_mut().zip(self.next..) {
            row.chain = chain;
        }
        let first = self.next;
        self.next += u64::try_from(rows.len()).unwrap();
        let group = tape::Group { resource: self.x, group: 0 };
        self.t.step(NodeIn::Boot { group, first, last: self.next - 1, end, rows: &rows });
    }

    /// The last entry group 0 applied.
    fn at(&self) -> u64 {
        self.t.node.group(1, 0).unwrap().0.applied()
    }

    /// Whether a take of the line answers the open.
    pub(super) fn opened(&mut self) -> bool {
        items(&self.t.take(1 << 20)).iter().any(|i| i.0 == wire::line::item::OPENED)
    }

    /// The code ask `ask` of link 1, a write to group 0, is answered, and
    /// where it is sent.
    fn ask(&mut self, ask: u64) -> (u8, Option<String>) {
        self.asks(W { resource: self.x, ..w(ask, 0, ask) })
    }

    /// As [`Follower::ask`], of the ask `w`.
    fn asks(&mut self, w: W) -> (u8, Option<String>) {
        self.t.step(NodeIn::Frame { link: 1, bytes: &framed(&w.bytes(), 1) });
        let [(1, f)] = &self.t.out.frames[..] else { panic!("one frame on link 1") };
        let read = frame::read(f, frame::CAP).unwrap();
        let m = read.messages().next().unwrap();
        let said = wire::answer::answer(m.flags, m.body, &mut Keys::new()).unwrap();
        assert_eq!(said.ask, w.ask);
        (said.code, said.moved_to.map(String::from))
    }

    /// The kind and the sub of each item a take gives a local reader.
    fn local(&mut self) -> Vec<(u8, u8)> {
        let took = items(&self.t.take(1 << 20)).into_iter();
        took.filter(|i| i.0 == 1 || i.0 == 11).map(|(kind, body)| (kind, body[0])).collect()
    }
}

/// The verb of each message in the last step's frames on `link`.
fn verbs(t: &T, link: u32) -> Vec<u8> {
    let of = t.out.frames.iter().filter(|(l, _)| *l == link);
    of.flat_map(|(_, f)| frame::read(f, frame::CAP).unwrap().messages().map(|m| m.verb).collect::<Vec<_>>()).collect()
}

/// Form 27: table 1 follows the server at `address`.
pub(super) fn follows(address: &str) -> NodeIn<'_> {
    NodeIn::Hand(Hand::Follows { resource: 1, address })
}

/// The open is answered at the first piece that has all there was, not
/// before; the app's reader gets what each later piece commits; no copy
/// speaks here; and health says that each group is read along, how far, and
/// who holds it.
/// To a client it is open: its check passes, its read is served from the
/// rows here, and its write and its fresh read are sent to the holder.
#[test]
fn n_follow_a_followed_table_is_open_and_goes_on_as_its_holder_does() {
    let (x, rows) = founded();
    let half = rows.len() / 2;
    let mut f = Follower::new(x);
    f.piece(&rows[..half - 1], Ends::More);
    assert!(!f.opened(), "the rows are not all here");
    f.piece(&rows[half - 1..half], Ends::Now);
    assert!(f.t.out.wake && f.opened());
    f.t.call3(&sub_msg(1, x, wire::flow::WHOLE, wire::flow::LOG, 0, &[], None));
    assert_eq!(f.local(), [], "read here: no end");
    let before = f.at();
    f.piece(&rows[half..], Ends::Now);
    assert!(f.at() > before);
    assert_eq!(f.local(), [(1, 1); 2], "the two writes that commit there; a system record is no reader's");
    f.piece(&[], Ends::Now);
    assert_eq!((f.t.node.copies().count(), f.t.node.held(&x)), (0, Some(1)));
    let read = [0, 1].map(|g| {
        let at = u8::try_from(f.t.node.group(1, g).unwrap().0.applied()).unwrap();
        let holder = [&[13][..], B.as_bytes()].concat();
        [&x[..], &[u8::try_from(g).unwrap(), 0, 3, 0, 0, at, at, 0, 0], &holder].concat()
    });
    assert_eq!(health(&mut f.t, wire::line::health::GROUP), read);
    f.t.client(1);
    assert_eq!(f.ask(2), (MOVED, Some(String::from(B))));
    assert_eq!(f.asks(W { kind: AskKind::Hint, ..w(3, 0, 3) }), (DONE, None));
    let mut read = sub_msg(7, x, wire::flow::ONE_READ, wire::flow::STATE, 0, &[], Some(&part(0)));
    f.t.frame(1, &framed(&read, 1));
    assert_eq!(verbs(&f.t, 1), [SNAP, END], "the row as it is here");
    read[1] = wire::flow::FRESH;
    f.t.frame(1, &framed(&read, 1));
    assert_eq!(ends(&f.t, 1), [(7, MOVED, Some(String::from(B)))]);
    f.t.done();
}

/// A check's answer names each live server of the folder (form 29), and the
/// one followed as who leads, for as long as the link to it has not gone
/// down; once another is followed, that one. Health names the others too.
#[test]
fn n_follow_a_check_names_the_folder_s_servers_and_who_holds_each_group() {
    let (x, rows) = founded();
    let mut f = Follower::new(x);
    f.piece(&rows, Ends::Now);
    f.t.client(1);
    let mut asks = 1;
    let mut named = |t: &mut T| {
        asks += 1;
        t.step(NodeIn::Frame { link: 1, bytes: &framed(&W { kind: AskKind::Hint, ..w(asks, 0, asks) }.bytes(), 1) });
        let m = frame::read(&t.out.frames[0].1, frame::CAP).unwrap().messages().next().unwrap();
        let said = wire::answer::answer(m.flags, m.body, &mut Keys::new()).unwrap();
        let of = |g: wire::answer::GroupRead<'_>| {
            let all: Vec<_> = g.members.map(|m| (m.peer, m.address.to_string())).collect();
            let leads = all.get(usize::from(g.leader)).map(|m| m.1.clone());
            (all, leads)
        };
        let groups: Vec<_> = said.check.unwrap().groups.map(of).collect();
        assert_eq!(groups[0], groups[1]);
        groups[0].clone()
    };
    let hosts = named(&mut f.t).0;
    let me = hosts.iter().position(|m| m.1 == MEMBERS[1].address).expect("this server is a member");
    let (d, e) = ("10.0.0.1:4001", "10.0.0.1:4002");
    let beside = |t: &mut T, all: &[&str]| {
        let mut list = Vec::new();
        tape::put_addresses(&mut list, &all.iter().map(|&a| a.into()).collect::<Vec<_>>());
        t.step(NodeIn::Hand(Hand::Beside { addresses: &list }));
    };
    let among = |others: &[&str]| {
        let mut all = hosts.clone();
        all.splice(me..me, others.iter().map(|&a| (hosts[me].0, a.into())));
        all
    };
    beside(&mut f.t, &[d, e]);
    f.t.step(follows(d));
    assert_eq!(named(&mut f.t), (among(&[d, e]), Some(d.into())));
    let text = |a: &str| [&[13][..], a.as_bytes()].concat();
    assert_eq!(health(&mut f.t, wire::line::health::BESIDE), [text(d), text(e)]);
    f.t.step(NodeIn::LinkUp { link: 9, hello: &hello_on(name_hash("shop", d), OPTS.disk) });
    assert_eq!(named(&mut f.t).1, Some(d.into()));
    f.t.step(NodeIn::LinkDown { link: 9 });
    assert_eq!(named(&mut f.t).1, None);
    f.t.step(follows(e));
    assert_eq!(named(&mut f.t), (among(&[d, e]), Some(e.into())));
    beside(&mut f.t, &[d]);
    assert_eq!(named(&mut f.t), (among(&[d]), None), "the one followed is not among those that live any more");
    f.t.done();
}

/// The app reads a followed table's log from its first entry, which is in
/// no ring here: the read is fed from the files, as on a table held. Once
/// the holder is another, it is owed when this table is followed again.
#[test]
fn n_follow_the_app_reads_the_log_below_the_ring() {
    let (x, rows) = founded();
    let mut f = Follower::on(ringed(x, &MEMBERS, 1), x);
    f.piece(&rows, Ends::Now);
    let slot = wire::slot::slot_of(part(0).as_bytes(), 4095);
    f.t.call3(&sub_msg(3, x, wire::flow::WHOLE, wire::flow::LOG, 0, &[(slot, 0)], None));
    let owed = |f: &Follower| f.t.node.feeds().map(|f| (f.link, f.sub, f.owed)).collect::<Vec<_>>();
    assert_eq!(owed(&f), [(0, 3, true)]);
    f.t.step(NodeIn::Hand(Hand::Holder { resource: 1, address: C }));
    assert_eq!(owed(&f), []);
    f.t.step(NodeIn::Store { resource: 1, form: KEEP, id: x });
    f.t.step(follows(C));
    assert_eq!(owed(&f), [(0, 3, true)]);
    f.t.done();
}

/// A client reads a table held here, which is lost with no word of who has
/// it: the read stands, and goes on with the rows followed.
#[test]
fn n_follow_a_client_s_read_goes_on_once_the_table_is_followed() {
    let (x, rows) = founded();
    let mut f = Follower::new(x);
    f.piece(&rows, Ends::Last);
    f.t.client(1);
    f.t.frame(1, &framed(&sub_msg(7, x, wire::flow::WHOLE, wire::flow::STATE, 0, &[], None), 1));
    f.t.step(NodeIn::Hand(Hand::Holder { resource: 1, address: "" }));
    f.t.step(NodeIn::Store { resource: 1, form: KEEP, id: x });
    assert_eq!(ends(&f.t, 1), []);
    f.t.step(follows(C));
    assert_eq!(ends(&f.t, 1), []);
    f.t.done();
}

/// A restore ends with no row when the table is lost before one was read, so
/// its groups are open and hold nothing; the next one begins with saves. A
/// client that reads what was there asks again once the first is loaded, as
/// one that comes meanwhile does, and gets every row at its place.
#[test]
fn n_follow_rows_saved_reach_whoever_read_the_group_empty() {
    let (x, rows) = founded();
    let pictures = |t: &mut T| {
        t.client(3);
        let subs = [0, 1].map(|g| sub_msg(1 + u64::from(g), x, wire::flow::WHOLE, wire::flow::STATE, g, &[], None));
        t.frame(3, &framed(&subs.concat(), 1));
        t.out.frames.clone()
    };
    let mut t = life(x, &rows, &BTreeMap::new());
    let whole: BTreeMap<_, _> = [0, 1].map(|g| ((x, g), save(&mut t, x, g).expect("nothing waits"))).into();
    let want = pictures(&mut t);
    let mut f = Follower::new(x);
    f.piece(&[], Ends::Last);
    f.t.client(1);
    let sub = |n| framed(&sub_msg(n, x, wire::flow::WHOLE, wire::flow::STATE, 0, &[], None), 1);
    f.t.frame(1, &sub(7));
    assert_eq!(verbs(&f.t, 1), [SNAP], "nothing is there");
    f.t.step(NodeIn::Hand(Hand::Holder { resource: 1, address: "" }));
    f.t.step(NodeIn::Store { resource: 1, form: KEEP, id: x });
    f.t.step(follows(C));
    for (part, at, bytes) in saves::runs(&whole[&(x, 0)].bytes) {
        f.t.step(NodeIn::Load { group: tape::Group { resource: x, group: 0 }, file: (1, 1, 1), part, at, bytes });
        assert_eq!(ends(&f.t, 1), if at == 0 { vec![(7, RETRY, None)] } else { vec![] });
        f.t.frame(1, &sub(8));
        assert_eq!(ends(&f.t, 1), [(8, RETRY, None)], "part {part}");
    }
    for (part, at, bytes) in saves::runs(&whole[&(x, 1)].bytes) {
        f.t.step(NodeIn::Load { group: tape::Group { resource: x, group: 1 }, file: (1, 1, 1), part, at, bytes });
    }
    f.next = 1;
    f.piece(&saves::above(x, &rows, &whole), Ends::Now);
    assert_eq!(pictures(&mut f.t), want);
    f.t.done();
}

/// The holder's log says what rows the table has (`resource-shape.1`): a
/// follower whose open said others tells its app the log's word, and serves
/// none of them.
#[test]
fn n_follow_the_word_is_the_holder_s() {
    let (x, rows) = founded();
    for (own, options) in (0u8..).zip(WORDS) {
        let mut f = Follower::open_as(after(x), x, options);
        f.piece(&rows[..1], Ends::More);
        assert_eq!(opened(&mut f.t), [], "open {own}: not all is read");
        f.piece(&rows[1..], Ends::Now);
        assert_eq!(opened(&mut f.t), [2], "open {own}");
        f.t.call3(&sub_msg(1, x, wire::flow::WHOLE, wire::flow::LOG, 0, &[], None));
        let ended = f.local().iter().any(|i| i.0 == 11);
        assert_eq!(ended, own != 2, "open {own}: rows of another make are not served");
        f.t.done();
    }
}

/// Wherever the pieces are cut, and whatever each says comes after it, the
/// last one leaves what a take that read every line at once does: the
/// saves byte for byte and the copies.
#[test]
fn n_follow_a_table_followed_and_then_taken_is_one_taken_at_once() {
    let (x, rows) = founded();
    let end = |t: &mut T| ([0, 1].map(|g| save(t, x, g).expect("nothing waits")), [0, 1].map(|g| t.view((x, g))));
    let want = end(&mut life(x, &rows, &BTreeMap::new()));
    for k in 0..=rows.len() {
        let mut f = Follower::new(x);
        f.piece(&rows[..k], Ends::Now);
        for row in &rows[k..] {
            f.piece(core::slice::from_ref(row), Ends::Now);
        }
        f.piece(&[], Ends::Last);
        assert!(end(&mut f.t) == want, "followed from line {k} on");
        f.t.client(1);
        assert_eq!(f.ask(2), (NO_LEADER, None), "line {k}: its own, and no leader yet");
        f.t.done();
    }
}

/// A client's ask of a table followed goes to its holder at once. As soon as
/// `io` holds the table here it waits for this server instead, for a moment at
/// a time, while the rest of the lines come, and what reads the rows goes on.
/// A take beaten after all follows the next holder.
#[test]
fn n_follow_a_table_taken_is_asked_for_here() {
    let (x, rows) = founded();
    let mut f = Follower::new(x);
    f.piece(&rows[..rows.len() - 1], Ends::Now);
    f.t.client(1);
    f.t.frame(1, &framed(&sub_msg(7, x, wire::flow::WHOLE, wire::flow::STATE, 0, &[], None), 1));
    let send = |f: &mut Follower, ask: u64| f.t.send(1, &[W { resource: x, ..w(ask, 0, ask) }]);
    let (moved, coming) = (
        |ask: u64, to: &str| a(1, ask, MOVED).to(to).hints(NONE).sent(),
        |ask: u64| A { retry: Some(kernel::COMING_MS), ..a(1, ask, RETRY) }.hints(NONE).sent(),
    );
    assert_eq!(send(&mut f, 2), [moved(2, B)]);
    f.t.stores.clear();
    f.t.step(follows(""));
    assert_eq!((send(&mut f, 3), f.t.stores.len(), ends(&f.t, 1)), (vec![coming(3)], 0, vec![]));
    f.t.step(follows(C));
    assert_eq!(send(&mut f, 4), [moved(4, C)]);
    f.t.step(follows(""));
    assert_eq!(send(&mut f, 5), [coming(5)]);
    f.piece(&rows[rows.len() - 1..], Ends::Last);
    assert_eq!((f.t.node.copies().count(), ends(&f.t, 1)), (2, vec![]));
    f.t.done();
}

/// The holder's place goes to another server start: the table is asked for
/// again, and nothing of the restore that read the first one's log starts a
/// copy. A form 27 that comes for it late says nothing.
#[test]
fn n_follow_a_followed_table_whose_holder_changes_is_asked_for_again() {
    let (x, rows) = founded();
    let mut f = Follower::new(x);
    f.piece(&rows, Ends::Now);
    let at = f.at();
    f.t.stores.clear();
    f.t.step(NodeIn::Hand(Hand::Holder { resource: 1, address: C }));
    assert_eq!((f.t.stores.len(), f.t.node.held(&x)), (1, None));
    f.t.step(follows(B));
    f.t.client(1);
    assert_eq!(f.ask(2), (MOVED, Some(String::from(C))), "asked for, it follows no one");
    f.piece(&[], Ends::Last);
    assert_eq!((f.t.node.copies().count(), f.at()), (0, at));
    f.t.step(NodeIn::Store { resource: 1, form: KEEP, id: x });
    f.t.step(follows(C));
    assert_eq!(f.ask(3), (MOVED, Some(String::from(C))));
    f.next = 1;
    f.piece(&rows, Ends::Now);
    assert_eq!(f.at(), at, "what it had applied is not applied again");
    f.piece(&[], Ends::Last);
    assert_eq!(f.t.node.copies().count(), 2);
    f.t.step(follows(C));
    assert_eq!(f.ask(4), (NO_LEADER, None), "no restore under way: it is its own");
    f.t.done();
}

/// The app's own ask of a table followed goes to its holder, on the link to
/// it, and its answer comes back up; with no link to it the ask waits its
/// turn, and one out as the link falls is `unknown`. A client's is told
/// where to go before there is a link, and once one fell to come again in a
/// moment, until the link is up again.
#[test]
fn n_follow_the_app_s_own_asks_go_to_the_holder() {
    let (x, rows) = founded();
    let mut f = Follower::new(x);
    f.piece(&rows, Ends::Now);
    f.opened();
    let own = |f: &mut Follower, ask: u64| f.t.hand(&[W { resource: x, ..w(ask, 0, ask) }]);
    let sent = |n: u64, number: u64| Sent::Q(Q { resource: x, ..qq(9, n, number) });
    f.t.client(1);
    // A start of the root that holds another table is no way to this one.
    for (link, address) in [(8, C), (9, B)] {
        own(&mut f, 1);
        assert_eq!((f.t.sent(), f.t.own()), (vec![], vec![a(0, 1, NO_LEADER).hints(NONE).sent()]));
        assert_eq!(f.ask(u64::from(link)), (MOVED, Some(String::from(B))));
        let hello = hello_on(name_hash("shop", address), OPTS.disk);
        assert_eq!(f.t.step(NodeIn::LinkUp { link, hello: &hello }), []);
        assert_eq!(f.t.sent(), [], "it is no machine: no PING, and no word of a log");
    }
    own(&mut f, 2);
    assert_eq!(f.t.sent(), [sent(0, 2)]);
    assert_eq!(f.t.messages(9, &answer_msg(0, DONE, Some(9), None)), []);
    assert_eq!(f.t.own(), [a(0, 2, DONE).version(9).hints(NONE).sent()]);
    own(&mut f, 3);
    assert_eq!(f.t.sent(), [sent(1, 3)]);
    f.t.step(NodeIn::LinkDown { link: 9 });
    assert_eq!(f.t.own(), [a(0, 3, UNKNOWN).hints(NONE).sent()]);
    let (moved, soon) = ((MOVED, Some(String::from(B))), (RETRY, None));
    assert_eq!(f.ask(2), soon);
    let mut fresh = sub_msg(7, x, wire::flow::ONE_READ, wire::flow::STATE, 0, &[], Some(&part(0)));
    fresh[1] = wire::flow::FRESH;
    f.t.frame(1, &framed(&fresh, 1));
    assert_eq!(ends(&f.t, 1), [(7, RETRY, None)]);
    let hello = hello_on(name_hash("shop", B), OPTS.disk);
    f.t.step(NodeIn::LinkUp { link: 10, hello: &hello });
    assert_eq!(f.ask(3), moved, "it lives");
    f.t.step(NodeIn::LinkUp { link: 11, hello: &hello });
    f.t.step(NodeIn::LinkDown { link: 10 });
    assert_eq!(f.ask(4), moved, "one of two links to it");
    f.t.done();
}

/// A fresh point of a table followed asks the holder for each group's read
/// index, on the link to it, or with none ends at once. It asks again at each
/// tick until it is told, as a holder that does not lead yet lets an ask go.
/// The holder answers for the folder, so it looks first (2.5); and the point
/// is reached once the rows here are as far as it said. No other word of
/// Raft's passes on such a link.
#[test]
fn n_follow_a_fresh_point_asks_the_holder() {
    let (x, mut h) = lone();
    let rows = |h: &T, from: u64| h.peers.journal.range(from..).map(|r| r.1.clone()).collect::<Vec<_>>();
    // Of one root, so of one Raft id.
    let mut f = Follower::on(among(x, &[Member { peer: h.peers.me_id(), ..MEMBERS[1] }]), x);
    f.piece(&rows(&h, 0), Ends::Now);
    f.opened();
    let carry = |out: &T, to: &mut T| {
        for (link, bytes) in &out.out.frames {
            assert_eq!((*link, to.frame(9, bytes)), (9, vec![]));
        }
    };
    let fresh = |f: &mut Follower| {
        f.t.step(NodeIn::Line(LineCall::Fresh { resource: 1 }));
        f.t.out.line
    };
    assert_eq!((fresh(&mut f), f.t.ended()), (1, vec![(1, false)]), "no way to the holder");
    for (t, address) in [(&mut h, C), (&mut f.t, B)] {
        assert_eq!(t.step(NodeIn::LinkUp { link: 9, hello: &hello_on(name_hash("shop", address), OPTS.disk) }), []);
    }
    let (at, more) = (f.at(), h.peers.last_chain() + 1);
    h.send(1, &[w(20, 0, 5)]);
    h.durable();
    assert_eq!(fresh(&mut f), 2);
    let asked = f.t.out.frames.clone();
    assert_eq!(asked.len(), 1, "both groups' in one frame");
    f.t.tick(1_000);
    assert_eq!(f.t.out.frames, asked);
    carry(&f.t, &mut h);
    assert_eq!((h.out.looks.len(), h.out.frames.len()), (2, 0), "it says nothing before the look");
    h.looked();
    // Of a life of this address before this one.
    let me = h.peers.me_id();
    let old = peers::appended((x, 0), (me, me, 0), 1, Kind::ReadIndex, Some(&[9; 16]));
    assert_eq!(f.t.messages(9, &old), []);
    carry(&h, &mut f.t);
    assert_eq!((f.at(), f.t.ended()), (at, vec![]), "a write the holder committed is not here yet");
    f.t.tick(1_001);
    assert_eq!(f.t.out.frames, [], "told, it asks no more");
    f.piece(&rows(&h, more), Ends::Now);
    assert_eq!((f.at(), f.t.ended()), (at + 1, vec![(2, true)]));
    f.t.done();
    assert_eq!(h.frame(9, &framed(&peers::timeout_now((x, 0), me, me, 9), 1)), [(9, BAD_SHAPE)]);
    h.done();
}

/// At the holder: an ask another start of its root sends on is judged as
/// any other, and one for a group another server leads is told where it
/// is, sent no further. The sender is no machine; and its ask of a table
/// this server closed is told `retry`, since the table is in the root yet.
#[test]
fn n_follow_a_holder_takes_what_the_root_s_other_starts_send_on() {
    let mut t = T::cluster();
    let machines = |t: &mut T| {
        let mut buf = vec![0; 4096];
        t.step(NodeIn::Line(LineCall::Health(&mut buf)));
        buf.truncate(usize::try_from(t.out.line).unwrap());
        buf
    };
    let before = machines(&mut t);
    assert_eq!(t.step(NodeIn::LinkUp { link: 9, hello: &hello_on(name_hash("shop", B), OPTS.disk) }), []);
    assert_eq!((t.sent(), machines(&mut t)), (vec![], before));
    t.gain(0, 1);
    assert_eq!(t.send(9, &[w(1, 0, 1).plain()]), []);
    assert_eq!(t.commits(0), [a(9, 1, DONE).version(1).sent()]);
    t.peer_leads(1);
    assert_eq!(t.send(9, &[w(2, 1, 1).plain()]), [a(9, 2, MOVED).to("peer:2").sent()]);
    t.step(NodeIn::Line(LineCall::Close { resource: 1 }));
    let early = A { retry: Some(kernel::EARLY_MS), ..a(9, 3, RETRY) };
    assert_eq!(t.send(9, &[w(3, 0, 2).plain()]), [early.sent()]);
    t.done();
}
