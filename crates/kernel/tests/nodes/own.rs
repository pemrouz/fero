//! N-own (server/DESIGN.md 2.10): a server's own asks, in call 1. At the
//! leader they are answered as kind 9 items at their commit, field 12 on the
//! hint's; refused at once with no leader known; forwarded once to the leader
//! known and its answer, a relayed `moved` and the deadline's `unknown` back
//! as kind 9; the judge's refusals and a loss's `unknown` as kind 9; a take's
//! order, kind 9 between the notices and kind 10, and the wake for one; a
//! bare mark from the line by its slot; and call 1's caller's faults, each a
//! panic after its record.

use super::subs::reader;
use super::*;
use wire::line::NOTES_VERB;

impl T {
    /// One hand-in of `asks`, each on local link 0: the count Node took,
    /// with nothing sent on a link.
    pub(super) fn hand(&mut self, asks: &[W]) -> u64 {
        let b: Vec<u8> = asks.iter().flat_map(|w| entry(0, w)).collect();
        self.step(NodeIn::Line(LineCall::HandIn(&b)));
        self.out.line
    }

    /// A take's kind 9 items, each read as a row reads an answer on its
    /// local link: the local link, the ask number, the number 0, then one
    /// whole `ANSWER` message to the item's end, whose ask number is the
    /// item's.
    fn own(&mut self) -> Vec<Sent> {
        let mut keys = Keys::new();
        let mut out = Vec::new();
        for (kind, body) in items(&self.take(1 << 16)) {
            if kind != 9 {
                continue;
            }
            let mut r = wire::Reader::new(&body);
            let link = r.u32().unwrap();
            let ask = r.varint().unwrap();
            assert_eq!(r.varint().unwrap(), 0, "an own ask's number in a run is 0");
            assert_eq!(r.u8().unwrap(), ANSWER, "a kind 9 item holds an ANSWER message");
            let flags = r.u8().unwrap();
            let len = r.u32().unwrap();
            let said = r.take(u64::from(len)).unwrap();
            assert!(r.is_done(), "the message ends the item");
            let a = read_a(link, flags, said, &mut keys);
            assert_eq!(a.ask, ask, "the item's ask number is its answer's");
            out.push(a.sent());
        }
        out
    }
}

#[test]
fn n_own_asks_at_the_leader_are_answered_as_kind_9_at_their_commit() {
    let mut t = T::cluster();
    t.gain(0, 1);
    let hint = W { kind: AskKind::Hint, ..w(0, 0, 1) };
    assert_eq!(t.hand(&[hint, w(1, 0, 1), w(2, 0, 2).plain()]), 3);
    assert_eq!(t.sent(), [], "an own ask's answer goes on no link");
    assert_eq!(t.proposed().iter().map(|p| p.0).collect::<Vec<_>>(), [0]);
    assert_eq!(t.own(), [a(0, 0, DONE).hints(ME_0).sent()], "the hint at once, field 12 with it");
    assert_eq!(t.commits(0), []);
    assert!(t.out.wake, "an answer waits: the main thread is woken");
    let done = [a(0, 1, DONE).version(1).hints(ME_0).sent(), a(0, 2, DONE).version(2).sent()];
    assert_eq!(t.own(), done);
    assert_eq!(t.own(), [], "each answer goes up once");
    // An empty hand-in takes nothing.
    assert_eq!(t.hand(&[]), 0);
    t.done();
}

/// N5 (`slot-table.3`) on an own ask: the judge's refusals go up.
#[test]
fn n_own_the_judge_s_refusals_go_up_as_kind_9() {
    let mut t = T::cluster();
    t.gain(0, 1);
    let asks = [W { guard: G::Version(5), stream: 1, ..w(0, 0, 1) }, W { stream: 4, ..w(1, 0, 3) }];
    assert_eq!(t.hand(&asks), 2);
    let want = [A { current: Some(0), ..a(0, 0, CONFLICT) }.hints(ME_0).sent(), a(0, 1, GAP).hints(ME_0).sent()];
    assert_eq!(t.own(), want);
    assert_eq!(t.proposed(), []);
    t.done();
}

/// N1 (`route-forward.1`) on an own ask: refused at once.
#[test]
fn n_own_with_no_leader_known_is_refused_at_once() {
    let mut t = T::cluster();
    // The open's kind 10 taken, so the next item wakes.
    t.take(1 << 16);
    assert_eq!(t.hand(&[w(0, 0, 1)]), 1);
    assert!(t.out.wake, "the refusal waits for a take");
    assert_eq!(t.own(), [a(0, 0, NO_LEADER).hints(NONE).sent()]);
    // The leader known, with its member link down: `moved` to it.
    t.peer_leads(1);
    t.step(NodeIn::LinkDown { link: peers::LINK + 1 });
    assert_eq!(t.hand(&[w(1, 1, 1)]), 1);
    assert_eq!(t.own(), [a(0, 1, MOVED).to("peer:2").hints([255, 0]).sent()]);
    t.done();
}

#[test]
fn n_own_forwarded_once_and_its_answer_back_as_kind_9() {
    let mut t = T::cluster();
    t.peer_leads(0);
    t.member(2, PEER);
    assert_eq!(t.tick(5), []);
    assert_eq!(t.hand(&[w(7, 0, 1)]), 1);
    assert_eq!(t.sent(), [q(2, 0, 1)]);
    // Its relay outlasts the step's end, though its origin is no link up.
    assert_eq!(t.messages(2, &answer_msg(0, DONE, Some(3), None)), []);
    assert_eq!(t.own(), [a(0, 7, DONE).version(3).hints(PEER_0).sent()]);
    // A relayed `moved` keeps its `where`, and the copy is not forwarded
    // again.
    assert_eq!(t.hand(&[w(8, 0, 2)]), 1);
    assert_eq!(t.sent(), [q(2, 1, 2)]);
    assert_eq!(t.messages(2, &answer_msg(1, MOVED, None, Some("other:3"))), []);
    assert_eq!(t.own(), [a(0, 8, MOVED).to("other:3").hints(PEER_0).sent()]);
    // Raft's word stands: the next copy goes to `PEER` again; at the
    // relay's deadline, `unknown`.
    assert_eq!(t.hand(&[W { copy: 1, ..w(9, 0, 2) }]), 1);
    assert_eq!(t.sent(), [Sent::Q(Q { copy: 1, ..qq(2, 2, 2) })]);
    assert_eq!(t.tick(1004), []);
    assert_eq!(t.own(), []);
    assert_eq!(t.tick(1005), []);
    assert_eq!(t.own(), [a(0, 9, UNKNOWN).hints(PEER_0).sent()]);
    t.done();
}

#[test]
fn n_own_a_loss_answers_unknown_as_kind_9() {
    let mut t = T::cluster();
    t.gain(0, 1);
    assert_eq!(t.hand(&[w(0, 0, 1)]), 1);
    assert_eq!(t.lose(0), []);
    assert_eq!(t.own(), [a(0, 0, UNKNOWN).hints(NONE).sent()]);
    t.done();
}

/// Pick 16's order: leadership, notices, answers, log items, opened.
#[test]
fn n_own_a_take_gives_kind_9_after_the_notices_and_before_an_open() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.gain(1, 1);
    assert_eq!(t.hand(&[w(0, 0, 1)]), 1);
    t.commits(0);
    let kinds: Vec<u8> = items(&t.take(1 << 16)).iter().map(|i| i.0).collect();
    assert_eq!(kinds, [3, 3, 7, 9, 10]);
    // An answer alone wakes the main thread once it has taken.
    assert_eq!(t.hand(&[W { kind: AskKind::Hint, ..w(1, 0, 1) }]), 1);
    assert!(t.out.wake);
    assert_eq!(t.hand(&[W { kind: AskKind::Hint, ..w(2, 0, 1) }]), 1);
    assert!(!t.out.wake, "no wake again before a take");
    assert_eq!(t.own(), [a(0, 1, DONE).hints([2, 2]).sent(), a(0, 2, DONE).hints([2, 2]).sent()]);
    t.done();
}

/// The same order with a local reader (call 3) in the take: the answers
/// come before the local readers' items (2.10, "Up: kind 9", item 5).
#[test]
fn n_own_a_take_gives_kind_9_before_the_local_readers_items() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.client(3);
    let p = part(0);
    t.commit(3, &p, 1);
    t.call3(&reader(3, &[]));
    let b2 = t.commit(3, &p, 2);
    assert_eq!(t.hand(&[W { kind: AskKind::Hint, ..w(0, 0, 1) }]), 1);
    let got = items(&t.take(1 << 20));
    let kinds: Vec<u8> = got.iter().map(|i| i.0).collect();
    assert_eq!(kinds, [3, 7, 9, 1, 10], "the answer, then the reader's batch, then the open's item");
    assert!(got[3].1.ends_with(&b2), "the batch is the reader's");
    t.done();
}

#[test]
fn n_own_a_bare_mark_from_the_line_goes_by_its_slot() {
    let mut t = T::cluster();
    t.gain(1, 1);
    let mark = |ask: u64, slot: u16| W { mark: true, slot, check: None, resource: id(), ..w(ask, 0, 1) };
    assert_eq!(t.hand(&[mark(0, 4095), W { stream: 6, ..mark(1, 7) }]), 2);
    assert_eq!(t.proposed().iter().map(|p| p.0).collect::<Vec<_>>(), [1]);
    assert_eq!(t.own(), [a(0, 1, NO_LEADER).sent()]);
    assert_eq!(t.commits(1), []);
    // A bare mark's answer carries no version: it changes no row.
    assert_eq!(t.own(), [a(0, 0, DONE).sent()]);
    t.done();
}

/// An entry of call 1 on local link 0.
fn with(verb: u8, flags: u8, body: &[u8]) -> Vec<u8> {
    let mut b = 0u32.to_le_bytes().to_vec();
    b.extend_from_slice(&[verb, flags]);
    b.extend_from_slice(&u32::try_from(body.len()).unwrap().to_le_bytes());
    b.extend_from_slice(body);
    b
}

/// The notes' entry (SHAPES 10.2) is for the tape: Node counts it, reads
/// none of it, and takes the entries around it as if it were not there.
#[test]
fn n_own_the_notes_are_counted_and_do_nothing() {
    let notes = with(NOTES_VERB, 0, &[0xff; 40]);
    let mut t = T::cluster();
    t.gain(0, 1);
    t.step(NodeIn::Line(LineCall::HandIn(&notes)));
    assert_eq!((t.out.line, t.sent(), t.proposed().len(), t.own()), (1, vec![], 0, vec![]));
    let around = [notes.clone(), entry(0, &w(1, 0, 1)), notes].concat();
    t.step(NodeIn::Line(LineCall::HandIn(&around)));
    assert_eq!((t.out.line, t.proposed().len()), (3, 1));
}

/// Call 1's caller's faults: a buffer that does not read as own asks, a
/// local link other than 0, another verb, an unnamed flag, an ask that
/// does not read strictly or is in a form with one meaning not its legal
/// one; and a `LinkUp` past 2^31. Each panics after its record, the input
/// whole as the step's one event.
#[test]
fn n_own_call_1_s_faults_panic_after_their_record() {
    let good = w(0, 0, 1).bytes();
    // The ask number, 0, as a long varint: a form with one meaning.
    let long = [&[0x80u8, 0x00][..], &good[7..]].concat();
    let cut = entry(0, &w(0, 0, 1));
    let rows: [(Vec<u8>, &str); 10] = [
        (vec![1, 2, 3], "does not read as own asks"),
        (vec![0, 0, 0, 0], "does not read as own asks"),
        (entry(1, &w(0, 0, 1)), "local link 1"),
        (with(ANSWER, good[1], &good[6..]), "verb 0x21"),
        (with(ASK, good[1] | 2, &good[6..]), "flags 0x3"),
        (with(NOTES_VERB, 1, &[]), "flags 0x1"),
        (cut[..cut.len() - 1].to_vec(), "does not read as own asks"),
        (with(ASK, good[1], &[&good[6..], &[0][..]].concat()), "Trailing"),
        (with(ASK, 0, &good[6..]), "does not read as own asks"),
        (with(ASK, good[1], &long), "LongVarint"),
    ];
    for (n, (bad, says)) in rows.iter().enumerate() {
        let mut t = T::cluster();
        let (said, grew) = fault(&mut t, NodeIn::Line(LineCall::HandIn(bad)));
        assert!(said.contains(says), "row {n}: {said}");
        let mut want = Vec::new();
        tape::put_event(&mut want, &tape::Event::HandIn(bad));
        assert_eq!(grew, want, "row {n}: the step's one event is the hand-in, whole");
    }
    let mut t = T::cluster();
    let h = hello(Role::Client, [0; 16]);
    let (said, grew) = fault(&mut t, NodeIn::LinkUp { link: 1 << 31, hello: &h });
    assert!(said.contains("past 2^31"), "{said}");
    let mut want = Vec::new();
    tape::put_event(&mut want, &tape::Event::LinkUp { link: 1 << 31, hello: &h });
    assert_eq!(grew, want);
}

#[cfg(feature = "switch")]
#[test]
fn n1_route_forward_1_off_bites_an_own_ask() {
    bites("route-forward.1", "nodes::own::n_own_with_no_leader_known_is_refused_at_once");
}

#[cfg(feature = "switch")]
#[test]
fn n5_slot_table_3_off_bites_an_own_ask() {
    bites("slot-table.3", "nodes::own::n_own_the_judge_s_refusals_go_up_as_kind_9");
}
