//! N-relay: an ask for a group another server leads, and who that is.
//!
//! - A client's write to such a group is forwarded once on the leader's
//!   member link, and its answer comes back under the client's own ask
//!   number; a relayed `moved` keeps its `where`; a relayed refusal goes back
//!   and the copy is not forwarded again; a deadline answers `unknown`; a
//!   late answer, and one for a client gone, go nowhere. Two Nodes, one
//!   forwarding to the other that leads, carry a write and its answer end to
//!   end in their own bytes.
//! - `r01` to `r06` and `r19` to `r21`: the forwarded copy byte for byte, a
//!   copy too big to forward refused at once and a relayed answer too big to
//!   pass back answered `unknown`, the leader known after a relayed `moved`
//!   and after drops, field 12's hint, a deadline before the first tick.
//! - `r22` to `r29`: the leader known from Raft's fact 8 (server/DESIGN.md
//!   2.5, "The leader known"), a follower forwarding to it, `no-leader` when
//!   it names none, Raft's word over a relayed one, field 12's hint, and who
//!   is next while this copy leads.

use super::*;

#[test]
fn n_relay_a_client_s_write_is_forwarded_once_and_its_answer_comes_back() {
    let mut t = T::cluster();
    t.peer_leads(0);
    t.member(2, PEER);
    t.client(1);
    assert_eq!(t.send(1, &[w(7, 0, 1)]), [q(2, 0, 1)]);
    assert_eq!(t.messages(2, &answer_msg(0, DONE, Some(3), None)), [a(1, 7, DONE).version(3).hints(PEER_0).sent()]);
    // The entry is gone: a late copy of the answer goes nowhere.
    assert_eq!(t.messages(2, &answer_msg(0, DONE, Some(3), None)), []);
    // The next copy takes the link's next number, with no check.
    assert_eq!(t.send(1, &[w(8, 0, 2).plain()]), [q(2, 1, 2)]);
    assert_eq!(
        t.messages(2, &answer_msg(1, CONFLICT, None, None)),
        [A { current: Some(0), ..a(1, 8, CONFLICT) }.sent()]
    );
    t.done();
}

#[test]
fn n_relay_a_moved_keeps_its_where_and_no_copy_goes_again() {
    let mut t = T::cluster();
    t.peer_leads(0);
    t.member(2, PEER);
    t.client(1);
    assert_eq!(t.send(1, &[w(7, 0, 1)]), [q(2, 0, 1)]);
    // `OTHER` leads now, says `PEER`: the client hears where, and sends
    // its next copy itself. Raft's word stands: field 12 names `PEER`.
    let moved = t.messages(2, &answer_msg(0, MOVED, None, Some("other:3")));
    assert_eq!(moved, [a(1, 7, MOVED).to("other:3").hints(PEER_0).sent()]);
    // The entry is gone: no copy goes again, and a late answer goes
    // nowhere.
    assert_eq!(t.messages(2, &answer_msg(0, NO_LEADER, None, None)), []);
    t.done();
}

#[test]
fn n_relay_a_deadline_answers_unknown() {
    let mut t = T::cluster();
    t.peer_leads(0);
    t.member(2, PEER);
    t.client(1);
    assert_eq!(t.tick(5), []);
    assert_eq!(t.send(1, &[w(7, 0, 1)]), [q(2, 0, 1)]);
    assert_eq!(t.tick(1004), []);
    assert_eq!(t.tick(1005), [a(1, 7, UNKNOWN).hints(PEER_0).sent()]);
    assert_eq!(t.messages(2, &answer_msg(0, DONE, Some(3), None)), [], "a late answer goes nowhere");
    t.done();
}

/// The leader's link down (server/DESIGN.md 2.5): each entry on it is
/// answered `unknown` in that step, one on another member's link is not,
/// and nothing more comes, not a late answer nor the deadline's. A newer
/// link of the same member ends the older one's entries too.
#[test]
fn n_relay_the_leader_s_link_down_answers_unknown_at_once() {
    let mut t = T::cluster();
    t.peer_leads(0);
    t.member(2, PEER);
    t.member(3, OTHER);
    t.heartbeat(T::key(1), 1, 2);
    t.client(1);
    assert_eq!(t.tick(5), []);
    let sent = t.send(1, &[w(7, 0, 1), w(8, 0, 2).plain(), w(9, 1, 1).plain()]);
    assert_eq!(sent, [q(2, 0, 1), q(2, 1, 2), q(3, 0, 1)]);
    // Field 12 names both leaders known, `PEER` and `OTHER`.
    let gone = [a(1, 7, UNKNOWN).hints([0, 1]).sent(), a(1, 8, UNKNOWN).sent()];
    assert_eq!(t.step(NodeIn::LinkDown { link: 2 }), []);
    assert_eq!(t.sent(), gone);
    // A newer link of `OTHER`, with the older one still up.
    assert_eq!(t.messages(2, &answer_msg(0, DONE, Some(3), None)), [], "a late answer goes nowhere");
    assert_eq!(t.up(4, Role::Member, OTHER), [(3, ENDED)]);
    assert_eq!(t.sent(), [a(1, 9, UNKNOWN).sent()]);
    assert_eq!(t.tick(5000), [], "nothing more at the deadline");
    t.done();
}

#[test]
fn n_relay_a_client_gone_ends_its_entries() {
    let mut t = T::cluster();
    t.peer_leads(0);
    t.member(2, PEER);
    t.client(1);
    assert_eq!(t.send(1, &[w(7, 0, 1)]), [q(2, 0, 1)]);
    assert_eq!(t.step(NodeIn::LinkDown { link: 1 }), []);
    assert_eq!(t.messages(2, &answer_msg(0, DONE, Some(3), None)), []);
    assert_eq!(t.tick(5000), []);
    t.done();
}

impl T {
    /// A second Node of the same cluster: `PEER`, with `NAME` open as
    /// resource 1.
    fn peer() -> T {
        let mut t = T::made(&NodeOpts { member: PEER, seed: [6; 16], ..OPTS });
        assert_eq!(t.open(NAME), 1);
        t
    }

    /// The one frame the last step sent, on `link`.
    fn frame_to(&self, link: u32) -> Vec<u8> {
        match &self.out.frames[..] {
            [(l, f)] if *l == link => f.clone(),
            f => panic!("the last step sent {f:?}, not one frame on link {link}"),
        }
    }
}

#[test]
fn n_relay_two_nodes_carry_a_write_and_its_answer_end_to_end() {
    // This server knows `PEER` leads group 0; `PEER` does.
    let mut t = T::cluster();
    t.peer_leads(0);
    t.member(2, PEER);
    t.client(1);
    let mut p = T::peer();
    p.gain(0, 1);
    p.member(4, [1; 16]);
    // The client's copy goes on to `PEER` in Node's own bytes, and `PEER`
    // judges it there and proposes its batch.
    assert_eq!(t.send(1, &[w(7, 0, 1)]), [q(2, 0, 1)]);
    assert_eq!(p.frame(4, &t.frame_to(2)), []);
    assert_eq!(p.sent(), []);
    assert_eq!(p.proposed().len(), 1);
    // At its commit `PEER` answers on the member link, under this server's
    // ask number, with no field 12: the copy it took had no check.
    assert_eq!(p.commits(0), [a(4, 0, DONE).version(1).sent()]);
    // That answer, in `PEER`'s own bytes, goes back to the client under
    // its ask number, with field 12.
    assert_eq!(t.frame(2, &p.frame_to(4)), []);
    assert_eq!(t.sent(), [a(1, 7, DONE).version(1).hints(PEER_0).sent()]);
    t.done();
    p.done();
}

#[cfg(feature = "switch")]
#[test]
fn n2_route_forward_2_off_bites() {
    bites("route-forward.2", "nodes::relay::n_relay_a_moved_keeps_its_where_and_no_copy_goes_again");
}

#[cfg(feature = "switch")]
#[test]
fn n3_route_forward_3_off_bites() {
    bites("route-forward.3", "nodes::relay::n_relay_a_deadline_answers_unknown");
    bites("route-forward.3", "nodes::relay::n_relay_the_leader_s_link_down_answers_unknown_at_once");
}

#[cfg(feature = "switch")]
#[test]
fn n4_client_sessions_14_off_bites() {
    bites("client-sessions.14", "nodes::relay::n_relay_a_moved_keeps_its_where_and_no_copy_goes_again");
}

/// An `ASK` write's message: ask `ask`, a check when given, field 3
/// `resource`, number `number`, floor `floor`, number before `before` and
/// call id `call` in stream 5, and a write of `value` to `[part, "r"]`.
#[allow(clippy::too_many_arguments)]
fn ask_bytes(
    ask: u64,
    check: Option<(&str, u8, u64)>,
    resource: [u8; 16],
    number: u64,
    floor: u64,
    before: u64,
    call: u64,
    part: &str,
    value: &[u8],
) -> Vec<u8> {
    let head = AskHead {
        ask,
        kind: AskKind::Write,
        resource,
        check: check.map(|(name, version, incarnation)| Check { name, version, incarnation }),
        stream: 5,
        number,
        floor,
        copy: 0,
        call_id: call,
        time_left: 1000,
        before,
        stage: 0,
        path: NO_PATH,
        count: 1,
    };
    let mut out = Vec::new();
    let at = begin_ask(&mut out, &head);
    put_ask_write(&mut out, Type::Update, &[Step::Text(part), Step::Text("r")], &[], None, Some(value), Guard::None);
    end_message(&mut out, at, 0).unwrap();
    out
}

/// A message `make` writes, `cap` bytes long: `make` is given a length to
/// fill, and the search moves it until the message is exactly `cap`.
fn exactly(cap: usize, make: impl Fn(usize) -> Vec<u8>) -> Vec<u8> {
    let mut len = cap - 200;
    loop {
        let m = make(len);
        match m.len().cmp(&cap) {
            core::cmp::Ordering::Equal => return m,
            core::cmp::Ordering::Less => len += cap - m.len(),
            core::cmp::Ordering::Greater => len -= m.len() - cap,
        }
    }
}

/// A client's write whose message is the frame's cap: ask number 5, no
/// check.
fn big_write() -> Vec<u8> {
    let p = part(0);
    exactly(usize::try_from(frame::CAP).unwrap(), |len| {
        let mut v = Vec::new();
        put_value(&mut v, &Value::Text("x".repeat(len)));
        ask_bytes(5, None, id(), 1, 0, 0, 1, &p, &v)
    })
}

/// A follower that knows `PEER` leads group 0 and has forwarded 128 copies
/// on member link 2, so its next ask number there takes two bytes; then a
/// client's write alone in a frame at the cap. The frames it sent on link
/// 2 in those two steps.
fn over_cap() -> (T, Vec<Vec<u8>>) {
    let mut t = T::cluster();
    t.peer_leads(0);
    t.member(2, PEER);
    t.client(1);
    let small: Vec<W> = (0..128u64).map(|k| W { stream: 100 + k, ..w(k, 0, 1).plain() }).collect();
    assert_eq!(t.send(1, &small).len(), 128);
    let mut to_leader = vec![t.frame_to(2)];
    assert_eq!(t.frame(1, &framed(&big_write(), 1)), [], "the client's frame is at the cap, not past it");
    to_leader.extend(t.out.frames.iter().filter(|(l, _)| *l == 2).map(|(_, f)| f.clone()));
    (t, to_leader)
}

/// A forwarded copy never passes the frame's cap: one that would is refused
/// at once, `moved` to the leader known, takes no ask number on the member
/// link and keeps no entry.
#[test]
fn r19_a_copy_too_big_to_forward_is_refused_at_once() {
    let (mut t, _) = over_cap();
    for (link, f) in &t.out.frames {
        assert_eq!(frame::read(f, frame::CAP).err(), None, "Node sent a frame past the cap on link {link}");
    }
    assert_eq!(t.sent(), [a(1, 5, MOVED).to("peer:2").sent()]);
    // The next copy forwarded takes number 128: the refused one took none.
    let next = t.send(1, &[W { stream: 300, ..w(6, 0, 1).plain() }]);
    assert_eq!(next, [Sent::Q(Q { stream: 300, ..qq(2, 128, 1) })]);
    t.done();
}

/// Finding 1's harm, seen from the leader: it takes every frame the
/// follower sends on their member link, the copy after the 128th too, and
/// keeps the link up.
#[test]
fn r19b_the_leader_keeps_the_member_link_up() {
    let (mut t, mut to_leader) = over_cap();
    assert_eq!(t.send(1, &[W { stream: 300, ..w(6, 0, 1).plain() }]).len(), 1);
    to_leader.push(t.frame_to(2));
    let mut p = T::peer();
    p.gain(0, 1);
    p.member(4, [1; 16]);
    for f in &to_leader {
        assert_eq!(p.frame(4, f), [], "the leader closed the member link");
    }
    assert_eq!(p.node.asks().count(), 1, "the leader read the copy after the 128th");
    t.done();
    p.done();
}

/// A copy whose message is exactly the frame's cap is forwarded, since the
/// cap itself is legal (`frame::read` refuses only a frame past it); the
/// forward's frame body is the cap, to the byte.
#[test]
fn r19d_a_copy_at_the_cap_is_forwarded() {
    let mut t = T::cluster();
    t.peer_leads(0);
    t.member(2, PEER);
    t.client(1);
    assert_eq!(t.frame(1, &framed(&big_write(), 1)), []);
    let f = t.frame_to(2);
    let read = frame::read(&f, frame::CAP).unwrap();
    assert_eq!(read.head.len, frame::CAP);
    assert_eq!(read.messages().count(), 1);
    t.done();
}

/// A relayed answer that would pass the frame's cap goes back as `unknown`,
/// with field 12, never sealed past the cap.
#[test]
fn r19c_a_relayed_answer_past_the_cap_goes_back_as_unknown() {
    let mut t = T::cluster();
    t.peer_leads(0);
    t.member(2, PEER);
    t.client(1);
    assert_eq!(t.send(1, &[w(7, 0, 1)]), [q(2, 0, 1)]);
    // The leader's `moved` fills its frame to the cap with a long `where`.
    let moved = exactly(usize::try_from(frame::CAP).unwrap(), |len| answer_msg(0, MOVED, None, Some(&"x".repeat(len))));
    // Raft's word stands: field 12 names `PEER`.
    assert_eq!(t.messages(2, &moved), [a(1, 7, UNKNOWN).hints(PEER_0).sent()]);
    t.done();
}

/// A relayed `moved` that names this server before its `Gained` makes neither
/// the refusal nor field 12 say it leads: Raft's word, `PEER`, stands.
#[test]
fn r21_a_relayed_moved_naming_this_server_names_no_leader_before_its_gain() {
    let mut t = T::cluster();
    t.peer_leads(0);
    t.member(2, PEER);
    t.client(1);
    assert_eq!(t.send(1, &[w(7, 0, 1)]), [q(2, 0, 1)]);
    // `PEER` hands the group to this server, whose `Gained` has not come.
    let back = t.messages(2, &answer_msg(0, MOVED, None, Some("me:1")));
    assert_eq!(back, [a(1, 7, MOVED).to("me:1").hints(PEER_0).sent()]);
    // The client's next copy here goes to `PEER` again.
    assert_eq!(t.send(1, &[W { copy: 1, ..w(8, 0, 1) }]), [Sent::Q(Q { copy: 1, ..qq(2, 1, 1) })]);
    // Its `Gained` comes: now the hint names this server.
    t.gain(0, 2);
    assert_eq!(t.send(1, &[W { kind: AskKind::Hint, ..w(9, 0, 1) }]), [a(1, 9, DONE).hints(ME_0).sent()]);
    t.done();
}

/// A deadline made before the first tick of a life counts from that tick, so
/// the first tick does not answer a copy that has had no time.
#[test]
fn r20_a_deadline_made_before_the_first_tick_counts_from_it() {
    let mut t = T::cluster();
    t.peer_leads(0);
    t.member(2, PEER);
    t.client(1);
    assert_eq!(t.send(1, &[w(7, 0, 1)]), [q(2, 0, 1)]);
    assert_eq!(t.tick(10_000), [], "the first tick of a life answered unknown");
    // A deadline made after the first tick counts from the last tick.
    assert_eq!(t.send(1, &[w(8, 0, 2)]), [q(2, 1, 2)]);
    assert_eq!(t.tick(10_999), []);
    assert_eq!(t.tick(11_000), [a(1, 7, UNKNOWN).hints(PEER_0).sent(), a(1, 8, UNKNOWN).hints(PEER_0).sent()]);
    t.done();
}

#[test]
fn r01_the_forwarded_copy_is_the_client_s_but_fields_1_3_and_4() {
    let mut t = T::cluster();
    t.peer_leads(0);
    t.member(2, PEER);
    t.client(1);
    let mut v = Vec::new();
    put_value(&mut v, &Value::Int(9));
    let p = part(0);
    // Number 6, floor 2, number before 4 and call id 300, two bytes in
    // field 19: every field but 1, 3 and 4, and flag bit 0, goes on as it
    // came.
    t.messages(1, &ask_bytes(7, Some((NAME, 1, 0)), [0; 16], 6, 2, 4, 300, &p, &v));
    let want = ask_bytes(0, None, id(), 6, 2, 4, 300, &p, &v);
    assert_eq!(t.out.frames.len(), 1);
    let (link, f) = &t.out.frames[0];
    assert_eq!(*link, 2);
    assert_eq!(&f[12..], &want[..], "the forwarded copy's bytes");
    t.done();
}

/// What the leader says later would find no resource.
#[test]
fn r02_a_close_answers_its_relays_unknown_at_once() {
    let mut t = T::cluster();
    t.peer_leads(0);
    t.member(2, PEER);
    t.client(1);
    assert_eq!(t.tick(1), []);
    assert_eq!(t.send(1, &[w(7, 0, 1)]), [q(2, 0, 1)]);
    t.step(NodeIn::Line(LineCall::Close { resource: 1 }));
    assert_eq!(t.sent(), [a(1, 7, UNKNOWN).sent()]);
    assert_eq!(t.tick(5000), [], "a deadline of a relay of a resource closed");
    assert_eq!(t.messages(2, &answer_msg(0, DONE, Some(3), None)), []);
    t.done();
}

#[test]
fn r03_a_relayed_moved_after_a_gain_leaves_this_copy_the_leader_known() {
    let mut t = T::cluster();
    t.peer_leads(0);
    t.member(2, PEER);
    t.client(1);
    assert_eq!(t.send(1, &[w(7, 0, 1)]), [q(2, 0, 1)]);
    t.gain(0, 2);
    let back = t.messages(2, &answer_msg(0, MOVED, None, Some("other:3")));
    assert_eq!(back, [a(1, 7, MOVED).to("other:3").hints(ME_0).sent()]);
    t.done();
}

#[test]
fn r04_an_answer_ends_only_the_entry_of_its_own_link() {
    let mut t = T::cluster();
    t.peer_leads(0);
    t.member(2, PEER);
    t.member(3, OTHER);
    t.client(1);
    assert_eq!(t.send(1, &[w(7, 0, 1)]), [q(2, 0, 1)]);
    assert_eq!(t.messages(3, &answer_msg(0, DONE, Some(3), None)), [], "OTHER's answer 0 is not link 2's");
    assert_eq!(t.messages(2, &answer_msg(0, DONE, Some(3), None)), [a(1, 7, DONE).version(3).hints(PEER_0).sent()]);
    t.done();
}

#[test]
fn r06_a_relayed_wrong_cluster_goes_back_without_field_12() {
    let mut t = T::cluster();
    t.peer_leads(0);
    t.member(2, PEER);
    t.client(1);
    assert_eq!(t.send(1, &[w(7, 0, 1)]), [q(2, 0, 1)]);
    assert_eq!(t.messages(2, &answer_msg(0, WRONG_CLUSTER, None, None)), [a(1, 7, WRONG_CLUSTER).sent()]);
    t.done();
}

#[test]
fn r08_an_apply_s_notice_wakes_the_main_thread() {
    let mut t = applied();
    t.take(1 << 16);
    assert_eq!(t.send(1, &[W { value: 2, ..w(1, 0, 2) }]), []);
    assert!(!t.out.wake);
    // Its row durable: not yet committed.
    t.durable();
    assert!(!t.out.wake);
    // Committed and applied in one step.
    t.commits(0);
    assert!(t.out.wake, "a notice made since the last take wakes the main thread");
    t.done();
}

impl T {
    /// Raft's word for group `g`, its fact 8: server `leader` leads in
    /// `term`, by its heartbeat, or none is known in `term`, by a peer's
    /// vote for a transfer.
    fn leads(&mut self, g: u16, term: u64, leader: Option<u32>) {
        match leader {
            Some(l) => self.heartbeat(T::key(g), term, l),
            None => self.vote_in(T::key(g), term),
        }
        assert_eq!(self.view(T::key(g)).told, (term, leader));
    }
}

#[test]
fn r22_a_follower_forwards_to_the_leader_fact_8_names() {
    let mut t = T::cluster();
    t.member(2, PEER);
    t.client(1);
    // No word of who leads: refused at once.
    assert_eq!(t.send(1, &[w(6, 0, 1)]), [a(1, 6, NO_LEADER).hints(NONE).sent()]);
    // Raft names `PEER` for group 0: the next copy goes there, with no
    // transfer seen, and its answer comes back.
    t.leads(0, 2, Some(1));
    assert_eq!(t.send(1, &[W { copy: 1, ..w(7, 0, 1) }]), [Sent::Q(Q { copy: 1, ..qq(2, 0, 1) })]);
    assert_eq!(t.messages(2, &answer_msg(0, DONE, Some(3), None)), [a(1, 7, DONE).version(3).hints(PEER_0).sent()]);
    // With its member link down, `moved` to it.
    assert_eq!(t.step(NodeIn::LinkDown { link: 2 }), []);
    assert_eq!(t.send(1, &[w(8, 0, 2)]), [a(1, 8, MOVED).to("peer:2").hints(PEER_0).sent()]);
    // Group 1 has had no word: no leader there.
    assert_eq!(t.send(1, &[w(9, 1, 1)]), [a(1, 9, NO_LEADER).hints(PEER_0).sent()]);
    t.done();
}

#[test]
fn r23_fact_8_with_none_answers_no_leader() {
    let mut t = T::cluster();
    t.peer_leads(0);
    t.member(2, PEER);
    t.client(1);
    // `PEER` was the leader known by its heartbeat; Raft now knows none.
    t.leads(0, 2, None);
    assert_eq!(t.send(1, &[w(7, 0, 1)]), [a(1, 7, NO_LEADER).hints(NONE).sent()]);
    // Raft's next word names `PEER` again.
    t.leads(0, 3, Some(1));
    assert_eq!(t.send(1, &[W { copy: 1, ..w(8, 0, 1) }]), [Sent::Q(Q { copy: 1, ..qq(2, 0, 1) })]);
    t.done();
}

#[test]
fn r25_a_relayed_moved_after_fact_8_leaves_raft_s_leader() {
    let mut t = T::cluster();
    t.member(2, PEER);
    t.member(3, OTHER);
    t.client(1);
    t.leads(0, 2, Some(1));
    assert_eq!(t.send(1, &[w(7, 0, 1)]), [q(2, 0, 1)]);
    // `PEER` says `OTHER` leads: the client hears it, and Raft's word
    // stands, so field 12 still names `PEER`.
    let back = t.messages(2, &answer_msg(0, MOVED, None, Some("other:3")));
    assert_eq!(back, [a(1, 7, MOVED).to("other:3").hints(PEER_0).sent()]);
    assert_eq!(t.send(1, &[W { copy: 1, ..w(8, 0, 1) }]), [Sent::Q(Q { copy: 1, ..qq(2, 1, 1) })]);
    // A relayed `no-leader` leaves it too.
    assert_eq!(t.messages(2, &answer_msg(1, NO_LEADER, None, None)), [a(1, 8, NO_LEADER).hints(PEER_0).sent()]);
    assert_eq!(t.send(1, &[W { copy: 2, ..w(9, 0, 1) }]), [Sent::Q(Q { copy: 2, ..qq(2, 2, 1) })]);
    // Raft's next word moves it.
    t.leads(0, 3, Some(2));
    assert_eq!(t.send(1, &[W { copy: 3, ..w(10, 0, 1) }]), [Sent::Q(Q { copy: 3, ..qq(3, 0, 1) })]);
    t.done();
}

#[test]
fn r26_a_follower_s_field_12_names_the_leader_fact_8_names() {
    let mut t = T::cluster();
    t.client(1);
    assert_eq!(t.send(1, &[hint(0)]), [a(1, 0, DONE).hints(NONE).sent()]);
    // `PEER` leads group 0 and `OTHER` group 1: one hint names both, by
    // their places in rising peer id.
    t.leads(0, 1, Some(1));
    t.leads(1, 1, Some(2));
    assert_eq!(t.send(1, &[hint(1)]), [a(1, 1, DONE).hints([0, 1]).sent()]);
    t.done();
}

/// Raft's word of a later term while this copy leads: its lead ends in
/// that step, and the leader the word names is the leader known.
#[test]
fn r27_a_word_of_a_later_term_ends_the_lead_and_names_the_next() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.client(1);
    assert_eq!(t.send(1, &[hint(0)]), [a(1, 0, DONE).hints(ME_0).sent()]);
    t.leads(0, 2, Some(1));
    assert!(!t.view(T::key(0)).leads);
    assert_eq!(items(&t.take(1 << 16)).iter().filter(|i| i.0 == 3).count(), 2, "the gain's item and the loss's");
    assert_eq!(t.send(1, &[hint(1)]), [a(1, 1, DONE).hints(PEER_0).sent()]);
    t.done();
}

/// Raft's word on who leads outlasts this copy's own gain and loss. A copy
/// forwarded before the gain is answered `moved` after the loss; the client
/// hears it, but the leader known stays the one the facts gave (none, since
/// no target was named while leading), so the next copy is refused
/// `no-leader`, not sent where the relayed word points.
#[test]
fn r29_raft_s_word_outlasts_a_gain_and_a_loss() {
    let mut t = T::cluster();
    t.member(2, PEER);
    t.member(3, OTHER);
    t.client(1);
    t.leads(0, 1, Some(1));
    assert_eq!(t.send(1, &[w(7, 0, 1)]), [q(2, 0, 1)]);
    t.gain(0, 2);
    assert_eq!(t.lose(0), []);
    let back = t.messages(2, &answer_msg(0, MOVED, None, Some("other:3")));
    assert_eq!(back, [a(1, 7, MOVED).to("other:3").hints(NONE).sent()]);
    assert_eq!(t.send(1, &[W { copy: 1, ..w(8, 0, 1) }]), [a(1, 8, NO_LEADER).hints(NONE).sent()]);
    t.done();
}
