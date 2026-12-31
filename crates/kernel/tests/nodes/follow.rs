//! N-follow (spec/DISK.md 2.13): a table another server start holds, whose
//! restore here reads the holder's log as it grows. Its rows are served
//! from the first piece that has all there was; every ask goes to the
//! holder; and the last piece ends the restore as any other's.

use alloc::collections::BTreeMap;

use kernel::opens::KEEP;
use wire::tape::Hand;

use super::lost::ends;
use super::saves::{after, founded, life, save};
use super::subs::sub_msg;
use super::*;

const B: &str = "10.0.0.2:4000";
const C: &str = "10.0.0.3:4000";

/// Server 1 in a new life that follows a table at `B`: the table's id, and
/// the number its restore's next row has.
struct Follower {
    t: T,
    x: [u8; 16],
    next: u64,
}

impl Follower {
    /// The table `x` opened, its restore told whose log it reads.
    fn new(x: [u8; 16]) -> Follower {
        let mut t = after(x);
        assert_eq!(t.open(NAME), 1);
        t.step(follows(B));
        Follower { t, x, next: 1 }
    }

    /// The next piece of the restore: `rows`, and what comes after it.
    fn piece(&mut self, rows: &[Row], end: Ends) {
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
    fn opened(&mut self) -> bool {
        items(&self.t.take(1 << 20)).iter().any(|i| i.0 == wire::line::item::OPENED)
    }

    /// The code ask `ask` of link 1, a write to group 0, is answered, and
    /// where it is sent.
    fn ask(&mut self, ask: u64) -> (u8, Option<String>) {
        let w = W { resource: self.x, ..w(ask, 0, ask) };
        self.t.step(NodeIn::Frame { link: 1, bytes: &framed(&w.bytes(), 1) });
        let [(1, f)] = &self.t.out.frames[..] else { panic!("one frame on link 1") };
        let read = frame::read(f, frame::CAP).unwrap();
        let m = read.messages().next().unwrap();
        let said = wire::answer::answer(m.flags, m.body, &mut Keys::new()).unwrap();
        assert_eq!(said.ask, ask);
        (said.code, said.moved_to.map(String::from))
    }

    /// The kind and the sub of each item a take gives a local reader.
    fn local(&mut self) -> Vec<(u8, u8)> {
        let took = items(&self.t.take(1 << 20)).into_iter();
        took.filter(|i| i.0 == 1 || i.0 == 11).map(|(kind, body)| (kind, body[0])).collect()
    }
}

/// Form 27: table 1 follows the server at `address`.
fn follows(address: &str) -> NodeIn<'_> {
    NodeIn::Hand(Hand::Follows { resource: 1, address })
}

/// The open is answered at the first piece that has all there was, not
/// before; the app's reader gets what each later piece commits; a client's
/// ask and read are sent to the holder; and no copy speaks here.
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
    f.t.client(1);
    assert_eq!(f.ask(2), (MOVED, Some(String::from(B))));
    f.t.frame(1, &framed(&sub_msg(7, x, wire::flow::WHOLE, wire::flow::STATE, 0, &[], None), 1));
    assert_eq!(ends(&f.t, 1), [(7, MOVED, Some(String::from(B)))]);
    f.t.done();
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
