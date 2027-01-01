//! N-route and N-refuse: which group an ask goes to, and what is refused at
//! once.
//!
//! - N-route: a hint and a write whose check passed get field 12; a check
//!   that fails gets `wrong-cluster` alone; a write at the leader is judged
//!   there, its batch proposed at the step's end and its answer sent at its
//!   commit; each write goes to the group its slot names; a root call is
//!   taken with no answer until its end, and a bare mark goes by the slot
//!   it carries; a row past its end goes at a tick of the copy that leads.
//! - N-refuse: no leader known, or a relayed copy here, is refused at once;
//!   the judge's refusals go out, its `bad-shape` below bytes as itself,
//!   the left-out code as `bad-shape` on a session's first send only and
//!   with no answer on a resend or a marked write; a loss answers `unknown`
//!   and a drop `moved` to its target or `no-leader`, and a drop after a
//!   loss nothing more.

use super::*;
use kernel::Known;
use wire::system::{put_group, put_system_ask_of, GroupKind, GroupRecord};

#[test]
fn n_route_a_hint_gets_done_and_field_12() {
    let mut t = T::cluster();
    t.client(1);
    let hint = W { kind: AskKind::Hint, ..w(4, 0, 1) };
    assert_eq!(t.send(1, core::slice::from_ref(&hint)), [a(1, 4, DONE).hints(NONE).sent()]);
    // Field 12 whole: the id, version 1, incarnation 0, no method, the
    // layout's two runs at 2,048, and both groups with the three servers
    // by peer id.
    let (_, f) = &t.out.frames[0];
    let read = frame::read(f, frame::CAP).unwrap();
    let m = read.messages().next().unwrap();
    let r = wire::answer::answer(m.flags, m.body, &mut Keys::new()).unwrap();
    let c = r.check.unwrap();
    assert_eq!((c.resource, c.version, c.incarnation), (id(), 1, 0));
    let runs: Vec<_> = c.layout.map(|r| (r.first, r.len, r.group)).collect();
    assert_eq!(runs, [(0, 2048, 0), (2048, 2048, 1)]);
    for (n, g) in c.groups.enumerate() {
        assert_eq!((g.number, g.incarnation), (u16::try_from(n).unwrap(), 0));
        let peers: Vec<(u64, &str)> = g.members.map(|m| (m.peer, m.address)).collect();
        assert_eq!(peers, [(10, "peer:2"), (20, "other:3"), (30, "me:1")]);
    }
    // Once this copy leads group 0, the hint names it.
    t.gain(0, 1);
    assert_eq!(t.send(1, &[hint]), [a(1, 4, DONE).hints(ME_0).sent()]);
    t.done();
}

#[test]
fn n_route_a_check_that_fails_gets_wrong_cluster_alone() {
    let mut t = T::cluster();
    t.client(1);
    // A name the dir holds no id for: a name it holds and has not opened
    // comes too early (spec/HEAL.md 2.13).
    let other = name_hash("shop", "nowhere");
    let bad = [
        W { check: Some(("nowhere", 1, 0)), ..w(0, 0, 1) },
        W { check: Some((NAME, 2, 0)), ..w(1, 0, 1) },
        W { check: Some((NAME, 1, 1)), ..w(2, 0, 1) },
        W { resource: other, ..w(3, 0, 1) },
        W { resource: other, ..w(4, 0, 1).plain() },
        W { resource: [0; 16], ..w(5, 0, 1).plain() },
    ];
    let want = |asks: &[u64]| -> Vec<Sent> { asks.iter().map(|n| a(1, *n, WRONG_CLUSTER).sent()).collect() };
    assert_eq!(t.send(1, &bad), want(&[0, 1, 2, 5]));
    // An id no table here has may be of one dropped: the store tells.
    assert_eq!(t.store_says(false, T::sent), want(&[3, 4]));
    // A check whose field 3 is the id passes, and so does no check with
    // the id: no leader is known, and only the check's answer has field 12.
    let good = [W { resource: id(), ..w(6, 0, 1) }, w(7, 0, 1).plain()];
    let want = [a(1, 6, NO_LEADER).hints(NONE).sent(), a(1, 7, NO_LEADER).sent()];
    assert_eq!(t.send(1, &good), want);
    t.done();
}

#[test]
fn n_route_a_check_of_a_name_the_journal_held_but_not_open_gets_retry() {
    // spec/HEAL.md 2.13, "An open that comes too early": the dir held the
    // ids of "later" and of `NAME`, and this life has opened neither.
    let held = [Known::kept("later", name_hash("shop", "later")), Known::kept(NAME, id())];
    let mut t = T::made(&NodeOpts { ids: &held, ..OPTS });
    t.client(1);
    let early = A { retry: Some(kernel::EARLY_MS), ..a(1, 0, RETRY) };
    let asks = [
        W { check: Some(("later", 1, 0)), ..w(0, 0, 1) },
        W { kind: AskKind::Hint, ..w(1, 0, 1) },
        // Field 3 naming the name's own id passes too.
        W { resource: id(), ..w(2, 0, 1) },
    ];
    let want = [early.clone().sent(), A { ask: 1, ..early.clone() }.sent(), A { ask: 2, ..early }.sent()];
    assert_eq!(t.send(1, &asks), want);
    // A name the dir did not hold, another id in field 3, a version
    // not spoken or another incarnation: `wrong-cluster`, as before.
    let other = name_hash("shop", "other");
    let bad = [
        W { check: Some(("other", 1, 0)), ..w(3, 0, 1) },
        W { resource: other, check: Some(("later", 1, 0)), ..w(4, 0, 1) },
        W { check: Some(("later", 2, 0)), ..w(5, 0, 1) },
        W { check: Some(("later", 1, 1)), ..w(6, 0, 1) },
        W { resource: id(), ..w(7, 0, 1).plain() },
    ];
    let want = |asks: &[u64]| -> Vec<Sent> { asks.iter().map(|n| a(1, *n, WRONG_CLUSTER).sent()).collect() };
    assert_eq!(t.send(1, &bad), want(&[3, 5, 6]));
    assert_eq!(t.store_says(false, T::sent), want(&[4, 7]));
    // Once the name is open, its check passes.
    assert_eq!(t.open(NAME), 1);
    assert_eq!(t.send(1, &[w(8, 0, 1)]), [a(1, 8, NO_LEADER).hints(NONE).sent()]);
    t.done();
}

#[test]
fn n_route_a_held_name_opened_and_closed_in_this_life_gets_wrong_cluster() {
    // spec/HEAL.md 2.13's pick: a dir holds a name's id until its app
    // closes the name in this life. Under one thread, by the Node's close.
    let held = [Known::kept(NAME, id())];
    let mut t = T::made(&NodeOpts { ids: &held, ..OPTS });
    t.client(1);
    let n = t.open(NAME);
    t.step(NodeIn::Line(LineCall::Close { resource: n }));
    assert_eq!(t.send(1, &[w(0, 0, 1)]), [a(1, 0, WRONG_CLUSTER).sent()]);
    t.done();
    // Under a thread a group, at the front, by the records of the calls: the
    // hub numbers each name not open from 1, and a close names its number.
    let mut f = T::made(&NodeOpts { ids: &held, threads: kernel::Threads::Group { thread: 0 }, ..OPTS });
    f.client(1);
    let call = |f: &mut T, e: &tape::Event<'_>| {
        let mut input = Vec::new();
        tape::put_body(&mut input, e);
        f.step(NodeIn::Called { call: 8, input: &input, threads: &[] });
    };
    let early = A { retry: Some(kernel::EARLY_MS), ..a(1, 0, RETRY) };
    call(&mut f, &tape::Event::Open { name: "other", options: IN_GROUPS });
    call(&mut f, &tape::Event::Open { name: NAME, options: IN_GROUPS });
    // A check the links still route to the front while the name is open.
    assert_eq!(f.send(1, &[w(0, 0, 1)]), [early.clone().sent()]);
    call(&mut f, &tape::Event::Open { name: NAME, options: IN_GROUPS });
    call(&mut f, &tape::Event::Close { resource: 1 });
    assert_eq!(f.send(1, &[w(1, 0, 1)]), [A { ask: 1, ..early }.sent()]);
    call(&mut f, &tape::Event::Close { resource: 2 });
    assert_eq!(f.send(1, &[w(2, 0, 1)]), [a(1, 2, WRONG_CLUSTER).sent()]);
    f.done();
}

#[test]
fn n_route_a_forward_of_a_name_the_journal_held_but_not_open_gets_retry() {
    // A forward carries no check (`relay.rs`). The leader that restarts, its
    // links up before its app's open, answers it `retry` as it does a check
    // (spec/HEAL.md 2.13): the server between passes the answer back, and
    // `wrong-cluster` there would end the client's write for good.
    let held = [Known::kept(NAME, id())];
    let other = name_hash("shop", "other");
    // The one Node, and the front of a thread a group.
    for threads in [OPTS.threads, kernel::Threads::Group { thread: 0 }] {
        let mut t = T::made(&NodeOpts { ids: &held, threads, ..OPTS });
        t.client(1);
        t.member(2, PEER);
        let early = A { retry: Some(kernel::EARLY_MS), ..a(2, 0, RETRY) };
        assert_eq!(t.send(2, &[W { resource: id(), ..w(0, 0, 1).plain() }]), [early.clone().sent()]);
        // So it does whatever id a member names; a client's id alone may be of another cluster.
        assert_eq!(t.send(2, &[W { resource: other, ..w(1, 0, 1).plain() }]), [A { ask: 1, ..early }.sent()]);
        assert_eq!(t.send(1, &[W { resource: id(), ..w(0, 0, 1).plain() }]), []);
        assert_eq!(t.store_says(false, T::sent), [a(1, 0, WRONG_CLUSTER).sent()]);
        t.done();
    }
}

#[test]
fn n_route_a_write_at_the_leader_is_answered_at_its_commit() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.client(1);
    // Judged here; its batch goes to Raft at the step's end, and takes its
    // place there: a journal row of its own.
    assert_eq!(t.send(1, &[w(0, 0, 1)]), []);
    let first = t.proposed();
    assert_eq!(first.iter().map(|p| p.0).collect::<Vec<_>>(), [0]);
    // So a second write's batch goes at its own step's end, before the
    // first commits.
    assert_eq!(t.send(1, &[w(1, 0, 2).plain()]), []);
    assert_eq!(t.proposed().len(), 1, "the next batch goes, the last has its place");
    // Each answer goes at its commit, here both at one: field 12 for the
    // check alone.
    let want = [a(1, 0, DONE).version(1).hints(ME_0).sent(), a(1, 1, DONE).version(2).sent()];
    assert_eq!(t.commits(0), want);
    // The commit of a batch to a client gone sends nothing.
    assert_eq!(t.send(1, &[w(2, 0, 3)]), []);
    assert_eq!(t.step(NodeIn::LinkDown { link: 1 }), []);
    assert_eq!(t.commits(0), []);
    t.done();
}

/// A held step seals nothing: its write waits in the open batch, and the
/// step after it seals what both touched, here two writes in one batch and
/// then a write alone at a tick, which touches nothing (spec/SHELL.md 2.2).
/// Each hold is on the tape just before the input it holds (kind 27).
#[test]
fn n_route_a_held_seal_goes_with_the_next_step() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.client(1);
    t.node.hold(&mut t.tape);
    assert_eq!(t.send(1, &[w(0, 0, 1)]), []);
    assert_eq!(t.proposed(), [], "a held step seals nothing");
    assert_eq!(t.send(1, &[w(1, 0, 2).plain()]), []);
    let p = t.proposed();
    assert_eq!(p.iter().map(|b| b.0).collect::<Vec<_>>(), [0], "one batch for the two steps");
    assert_eq!(expiries(&p[0].1).len(), 2, "both writes in it");
    let want = [a(1, 0, DONE).version(1).hints(ME_0).sent(), a(1, 1, DONE).version(2).sent()];
    assert_eq!(t.commits(0), want);
    t.node.hold(&mut t.tape);
    assert_eq!(t.send(1, &[w(2, 0, 3).plain()]), []);
    assert_eq!(t.proposed(), []);
    t.tick(10);
    assert_eq!(t.proposed().iter().map(|b| b.0).collect::<Vec<_>>(), [0], "the tick seals the held group");
    let read = tape::read(&t.tape.buf).unwrap();
    let kinds: Vec<u8> = read.iter().map(|e| e.kind()).collect();
    let held: Vec<usize> = (0..kinds.len()).filter(|&i| kinds[i] == tape::kind::HELD).collect();
    assert_eq!(held.len(), 2, "{kinds:?}");
    assert!(held.iter().all(|&i| kinds[i + 1] == tape::kind::FRAME), "each hold just before its frame: {kinds:?}");
    t.done();
}

/// A member's group record (an `ASK` of kind 6, SHAPES 7.5) and a write
/// in one frame, at the copy that leads the home group: the record goes
/// in a batch of its own, put just before the seal, so the write is
/// judged into a batch of its own too and each applies as judged
/// (spec/HEAL.md 2.5, "What Node does with the output"). Red when the
/// record goes into the open batch at once: the write joins it, its tail
/// row is sealed with the next batch, and that batch's apply reads it
/// past its end.
#[test]
fn n_route_a_member_s_group_record_goes_in_a_batch_of_its_own() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.member(2, PEER);
    t.client(1);
    let placement = [10, 20, 30];
    let g = GroupRecord {
        group: 1,
        incarnation: 0,
        voters: &[],
        learners: &[],
        leader: 0,
        placement: &placement,
        preferred: 0,
        kind: GroupKind::FirstPlacement,
        at: 0,
    };
    let (mut body, mut m) = (Vec::new(), Vec::new());
    put_group(&mut body, &g);
    put_system_ask_of(&mut m, 9, &id(), 0, &body).unwrap();
    m.extend(w(0, 0, 1).bytes());
    assert_eq!(t.messages(2, &m), [a(2, 9, DONE).sent()]);
    assert_eq!(t.proposed().len(), 2, "the write's batch, then the record's");
    assert_eq!(t.commits(0), [a(2, 0, DONE).version(1).hints(ME_0).sent()]);
    t.send(1, &[w(1, 0, 2).plain()]);
    assert_eq!(t.commits(0), [a(1, 1, DONE).version(2).sent()]);
    t.done();
}

#[test]
fn n_route_each_write_goes_to_the_group_its_slot_names() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.gain(1, 1);
    t.client(1);
    assert_eq!(t.send(1, &[w(0, 1, 1), w(1, 0, 1)]), []);
    assert_eq!(t.proposed().iter().map(|p| p.0).collect::<Vec<_>>(), [0, 1]);
    // Each batch holds its group's write: group 0's names group 0.
    for (g, batch) in t.proposed() {
        assert_eq!(&batch[4..20], &id(), "group {g}'s batch names the resource");
    }
    assert_eq!(t.commits(1), [a(1, 0, DONE).version(1).hints([2, 2]).sent()]);
    t.done();
}

/// The expiry records a batch holds, each its reason (`wire`'s record
/// read in place).
fn expiries(batch: &[u8]) -> Vec<Option<wire::record::Reason>> {
    let mut keys = Keys::new();
    let b = wire::batch::read(batch, &mut keys).expect("a proposed batch reads strictly");
    b.records().map(|r| r.reason()).collect()
}

/// A row with a ttl in a group that takes no other write goes once its
/// end passes, at a tick and nothing else (spec/SURFACE.md 5.13, "A quiet
/// group"; 7.2 item 31). An expiry record is made at a seal, and a step's
/// end seals only the groups the step touched (spec/SHELL.md 2.15), so
/// before the fix a tick made no batch, and the row stayed for ever.
#[test]
fn n_route_a_quiet_group_s_row_goes_at_a_tick_past_its_end() {
    let mut t = T::cluster();
    t.tick(10);
    t.gain(0, 1);
    t.client(1);
    assert_eq!(t.send(1, &[W { ttl: 1_000, ..w(0, 0, 1) }]), []);
    assert_eq!(t.proposed().len(), 1, "the write's batch");
    assert_eq!(t.commits(0), [a(1, 0, DONE).version(1).hints(ME_0).sent()]);
    // Ticks alone: none before the end makes a batch.
    for ms in [20, 500, 1_000] {
        t.tick(ms);
        assert_eq!(t.proposed(), [], "no batch at {ms} ms, before the row's end");
    }
    // The first tick past the end seals the group: one expiry, reason ttl.
    t.tick(1_100);
    let p = t.proposed();
    assert_eq!(p.iter().map(|b| b.0).collect::<Vec<_>>(), [0], "the quiet group's batch at the tick past its end");
    assert_eq!(expiries(&p[0].1), [Some(wire::record::Reason::Ttl)]);
    // Committed, the row is gone, and no tick after makes another batch.
    assert_eq!(t.commits(0), []);
    for ms in [1_200, 5_000] {
        t.tick(ms);
        assert_eq!(t.proposed(), [], "no batch at {ms} ms: nothing is left to go");
    }
    t.done();
}

/// A ttl counts from the write's own step, not from the group's last seal
/// (spec/SURFACE.md 5.13 pick 1): after ticks that touch nothing, a set
/// with a ttl of 1,000 ms at 60,000 ms makes no expiry in its own batch,
/// and its row goes at the first tick past 61,000 ms.
#[test]
fn n_route_a_ttl_on_a_quiet_group_counts_from_its_write() {
    let mut t = T::cluster();
    t.tick(10);
    t.gain(0, 1);
    t.client(1);
    t.tick(60_000);
    assert_eq!(t.send(1, &[W { ttl: 1_000, ..w(0, 0, 1) }]), []);
    let p = t.proposed();
    assert_eq!(expiries(&p[0].1), [None], "the write's batch holds the write alone");
    assert_eq!(t.commits(0), [a(1, 0, DONE).version(1).hints(ME_0).sent()]);
    t.tick(61_000);
    assert_eq!(t.proposed(), [], "no batch before the row's end");
    t.tick(61_100);
    assert_eq!(expiries(&t.proposed()[0].1), [Some(wire::record::Reason::Ttl)]);
    t.done();
}

/// A follower that gains builds its heap of ends from the rows it applied,
/// and so owes Node its earliest end as a wake (spec/SURFACE.md 5.13,
/// "A quiet group"): a row with a ttl it applied from its leader goes at the
/// first tick past its end once it leads, with no write.
#[test]
fn n_route_a_follower_s_row_goes_once_it_leads() {
    let mut first = T::cluster();
    first.tick(10);
    first.gain(0, 1);
    first.client(1);
    assert_eq!(first.send(1, &[W { ttl: 1_000, ..w(0, 0, 1) }]), []);
    let batch = first.proposed().remove(0).1;
    let mut t = T::cluster();
    t.tick(10);
    t.peer_leads(0);
    t.feed(T::key(0), 1, &[&[], &batch], true);
    t.tick(20);
    t.gain(0, 2);
    for ms in [30, 1_000] {
        t.tick(ms);
        assert_eq!(t.proposed(), [], "no batch at {ms} ms, before the row's end");
    }
    t.tick(1_100);
    let p = t.proposed();
    assert_eq!(p.iter().map(|b| b.0).collect::<Vec<_>>(), [0], "the batch at the tick past its end");
    assert_eq!(expiries(&p[0].1), [Some(wire::record::Reason::Ttl)]);
    t.done();
}

/// A copy that leads again builds its heap of ends from the rows it holds,
/// and so owes Node its earliest end as a wake (spec/SURFACE.md 5.13,
/// "A quiet group"): a row with a ttl set in its first term goes at the
/// first tick past its end once it leads again, with no write.
#[test]
fn n_route_a_row_s_end_wakes_a_copy_that_leads_again() {
    let mut t = T::cluster();
    t.tick(10);
    t.gain(0, 1);
    t.client(1);
    assert_eq!(t.send(1, &[W { ttl: 1_000, ..w(0, 0, 1) }]), []);
    assert_eq!(t.commits(0).len(), 1, "the write's answer");
    t.lose(0);
    t.tick(20);
    t.gain(0, 3);
    for ms in [30, 1_000] {
        t.tick(ms);
        assert_eq!(t.proposed(), [], "no batch at {ms} ms, before the row's end");
    }
    t.tick(1_100);
    let p = t.proposed();
    assert_eq!(p.iter().map(|b| b.0).collect::<Vec<_>>(), [0], "the batch at the tick past its end");
    assert_eq!(expiries(&p[0].1), [Some(wire::record::Reason::Ttl)]);
    t.done();
}

/// An expiry whose batch Raft drops ends its step (`writer-judging.11`;
/// spec/SHELL.md 2.6, "A step's end"): the drop builds the log end again
/// with the row still past its end, and a seal in the same step would make
/// the same batch, dropped again without end. The row goes once Raft takes
/// a batch again. It runs on a thread of its own, so a step that never
/// ends fails the row.
#[test]
fn n_route_a_dropped_expiry_ends_its_step_and_goes_later() {
    let (tell, told) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        // A leader whose uncommitted bytes are at their cap takes no batch.
        let consensus = kernel::Dials { uncommitted: 1, ..peers::DIALS };
        let mut t = T::made(&NodeOpts { consensus, ..OPTS });
        t.open(NAME);
        t.tick(10);
        t.gain(0, 1);
        t.client(1);
        assert_eq!(t.send(1, &[W { ttl: 1_000, ..w(0, 0, 1) }]), []);
        assert_eq!(t.commits(0), [a(1, 0, DONE).version(1).hints(ME_0).sent()]);
        assert_eq!(t.send(1, &[W { row: "s", ..w(1, 0, 2).plain() }]), []);
        assert_eq!(t.proposed().len(), 1, "a batch not committed yet");
        for ms in [1_100, 1_200] {
            t.tick(ms);
            assert_eq!(t.proposed(), [], "the expiry's batch is dropped at {ms} ms");
        }
        tell.send(()).unwrap();
        assert_eq!(t.commits(0), [a(1, 1, DONE).version(2).sent()]);
        let mut p = t.proposed();
        if p.is_empty() {
            t.tick(1_300);
            p = t.proposed();
        }
        assert_eq!(expiries(&p[0].1), [Some(wire::record::Reason::Ttl)], "the row goes once a batch is taken");
        t.commits(0);
        t.tick(1_400);
        assert_eq!(t.proposed(), [], "nothing is left to go");
        t.done();
        tell.send(()).unwrap();
    });
    for _ in 0..2 {
        told.recv_timeout(core::time::Duration::from_secs(10)).expect("each step ends");
    }
}

/// While Raft's uncommitted bytes are at their cap, one row past its end
/// costs one drop, not one a step: each drop folds the whole uncommitted
/// log again, and a thread steps for each frame of every group it holds.
/// With no commit, a tick a second on tries again.
#[cfg(feature = "tally")]
#[test]
fn n_route_a_dropped_expiry_is_not_made_again_at_each_step() {
    let consensus = kernel::Dials { uncommitted: 1, ..peers::DIALS };
    let mut t = T::made(&NodeOpts { consensus, ..OPTS });
    t.open(NAME);
    t.tick(10);
    t.gain(0, 1);
    t.client(1);
    t.send(1, &[W { ttl: 1_000, ..w(0, 0, 1) }]);
    t.commits(0);
    // The log past the applied state: a batch of 100 records, not committed.
    let asks: Vec<W> = (2..102).map(|n| W { row: "s", ..w(n, 0, n).plain() }).collect();
    t.send(1, &asks);
    assert_eq!(t.proposed().len(), 1);
    let walked = |t: &T| t.node.group(1, 0).unwrap().0.tally().reset_rows;
    let before = walked(&t);
    t.tick(1_100);
    let one = walked(&t) - before;
    assert!(one >= 100, "the drop walks the log past the applied state: {one} rows");
    for n in 0..50 {
        t.send(1, &[W { kind: AskKind::Hint, ..w(n, 0, 1) }]);
    }
    assert_eq!(walked(&t) - before, one, "50 frames that write nothing walk no more");
    for now in [2_200, 2_205] {
        t.tick(now);
    }
    assert_eq!(walked(&t) - before, 2 * one, "a second on, the next step tries again");
    t.done();
}

/// The wakes over two groups, a row written again with no ttl, and the
/// heap made again (spec/SURFACE.md 5.13, "A quiet group"): each group's
/// rows go at the first tick past their end, a wake whose end went makes
/// no batch, and 65 wakes each below the last, one past the heap's first
/// room of 64, so the last seal makes it again, all still go, each at the
/// first tick past its end.
#[test]
fn n_route_a_quiet_group_s_wakes_keep_each_end() {
    let mut t = T::cluster();
    t.tick(10);
    t.gain(0, 1);
    t.gain(1, 1);
    t.client(1);
    let set = |t: &mut T, ask: u64, g: u16, number: u64, row: &'static str, ttl: u64| {
        assert_eq!(t.send(1, &[W { ttl, row, ..w(ask, g, number) }]), []);
        assert_eq!(t.commits(g).len(), 1, "the write's answer");
    };
    // Group 0 ends at 1,010 and group 1 at 2,010; group 0's other row is
    // written again with no ttl, so its wake at 510 finds no end.
    set(&mut t, 0, 0, 1, "a", 1_000);
    set(&mut t, 1, 1, 1, "b", 2_000);
    set(&mut t, 2, 0, 2, "c", 500);
    set(&mut t, 3, 0, 3, "c", 0);
    t.tick(600);
    assert_eq!(t.proposed(), [], "the wake at 510 finds its end gone: no batch");
    t.tick(1_100);
    let p = t.proposed();
    assert_eq!(p.iter().map(|b| b.0).collect::<Vec<_>>(), [0], "group 0's row goes, group 1's waits");
    assert_eq!(expiries(&p[0].1), [Some(wire::record::Reason::Ttl)]);
    t.commits(0);
    t.tick(2_100);
    let p = t.proposed();
    assert_eq!(p.iter().map(|b| b.0).collect::<Vec<_>>(), [1], "group 1's row goes at its end");
    t.commits(1);
    // 65 rows, each set at the same writer time, 2,100, with a ttl below
    // the one before: every seal pushes a wake.
    let rows: Vec<&'static str> = (0..65).map(|k| &*Box::leak(format!("w{k}").into_boxed_str())).collect();
    for (k, row) in (0u64..).zip(&rows) {
        set(&mut t, 10 + k, 0, 4 + k, row, 10_000 - 100 * k);
    }
    // Row k ends at 12,100 - 100 k, from 5,700 to 12,100; at each tick,
    // the rows whose end is below it have gone, and no other.
    let mut gone = 0;
    for ms in (5_000..12_400).step_by(50) {
        t.tick(ms);
        for (g, batch) in t.proposed() {
            assert_eq!(g, 0);
            gone += expiries(&batch).len();
        }
        let due = (0..65u64).filter(|k| 12_100 - 100 * k < ms).count();
        assert_eq!(gone, due, "the rows gone at {ms}");
        t.commits(0);
    }
    assert_eq!(gone, 65, "every row went");
    t.done();
}

/// A root call is taken at once, with no answer until its end (N-call's
/// rows). A bare mark goes by the output slot it carries, as a write by
/// its partition's: judged in the group its slot names when this copy
/// leads it, refused at once when no leader is known, and forwarded once
/// when another is (server/DESIGN.md 2.10).
#[test]
fn n_route_a_root_call_is_taken_and_a_bare_mark_goes_by_its_slot() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.client(1);
    let call = W { kind: AskKind::Call, ..w(0, 0, 1) };
    let mark = |ask: u64, slot: u16| W { mark: true, slot, check: None, resource: id(), ..w(ask, 0, 1) };
    // Slot 2,048 is group 1's: no leader is known there.
    assert_eq!(t.send(1, &[call, mark(1, 7), mark(2, 2048)]), [a(1, 2, NO_LEADER).sent()]);
    assert_eq!(t.proposed().iter().map(|p| p.0).collect::<Vec<_>>(), [0]);
    // A bare mark's answer carries no version: it changes no row.
    assert_eq!(t.commits(0), [a(1, 1, DONE).sent()]);
    // Slot 2,047 is group 0's, judged here; slot 4,095 group 1's, whose
    // leader, `PEER`, is known: forwarded once.
    t.peer_leads(1);
    t.member(2, PEER);
    let sent = t.send(1, &[W { stream: 6, ..mark(3, 2047) }, mark(4, 4095)]);
    assert_eq!(sent, [Sent::Q(Q { stream: 5 | 1 << 63, ..qq(2, 0, 1) })]);
    assert_eq!(t.proposed().iter().map(|p| p.0).collect::<Vec<_>>(), [0]);
    t.done();
}

#[test]
fn n_refuse_with_no_leader_known_at_once() {
    let mut t = T::cluster();
    t.client(1);
    assert_eq!(t.send(1, &[w(0, 0, 1)]), [a(1, 0, NO_LEADER).hints(NONE).sent()]);
    // The leader known, with its member link down: `moved` to it.
    t.peer_leads(1);
    t.step(NodeIn::LinkDown { link: peers::LINK + 1 });
    assert_eq!(t.send(1, &[w(1, 1, 1)]), [a(1, 1, MOVED).to("peer:2").hints([255, 0]).sent()]);
    t.done();
}

#[test]
fn n_refuse_a_relayed_copy_this_copy_does_not_lead() {
    let mut t = T::cluster();
    t.member(2, PEER);
    // A member's copy is never forwarded again: `no-leader`, or `moved`
    // to the leader known.
    assert_eq!(t.send(2, &[w(0, 0, 1).plain()]), [a(2, 0, NO_LEADER).sent()]);
    t.peer_leads(0);
    t.member(3, OTHER);
    assert_eq!(t.send(3, &[w(0, 0, 1).plain()]), [a(3, 0, MOVED).to("peer:2").sent()]);
    t.done();
}

#[test]
fn n_refuse_the_judge_s_refusals_go_out() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.client(1);
    let asks = [
        // A stale guard, a field write to a row not there, what slice 1
        // leaves out, and a number before past the mark, each in a stream
        // of its own.
        W { guard: G::Version(5), stream: 1, ..w(0, 0, 1) },
        W { field: Some("f"), stream: 2, ..w(1, 0, 1) },
        W { guard: G::LeftOut, stream: 3, ..w(2, 0, 1) },
        W { stream: 4, ..w(3, 0, 3) },
    ];
    let want = [
        A { current: Some(0), ..a(1, 0, CONFLICT) }.hints(ME_0).sent(),
        a(1, 1, ABSENT_ROW).hints(ME_0).sent(),
        a(1, 2, LEFT_OUT_AS).hints(ME_0).sent(),
        a(1, 3, GAP).hints(ME_0).sent(),
    ];
    assert_eq!(t.send(1, &asks), want);
    assert_eq!(t.proposed(), []);
    t.done();
}

/// The kernel answers a field write below bytes `bad-shape` itself, and
/// Node sends it as it is. The kernel's `LEFT_OUT` is never logged, and the
/// client reads `bad-shape` as logged on a resend and on a marked write, so
/// Node sends `bad-shape` for it on a session's first send only, and no
/// answer to a resend's or a marked write's (server/DESIGN.md 2.5, "After
/// the owner's answer"). The judge takes a marked write as any write, so
/// the marked write here is one the judge leaves out, by its guard, as the
/// session's are.
#[test]
fn n_refuse_bad_shape_below_bytes_goes_out_and_left_out_only_on_a_first_send() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.client(1);
    // A row of bytes, then a field write below them by a name, in a
    // stream of its own: refused `bad-shape`, resting on the open batch.
    let asks = [W { bytes: true, stream: 6, ..w(0, 0, 1) }, W { field: Some("c"), stream: 7, ..w(1, 0, 1) }];
    assert_eq!(t.send(1, &asks), []);
    assert_eq!(t.proposed().len(), 1);
    let sent = t.commits(0);
    assert_eq!(sent, [a(1, 0, DONE).version(1).hints(ME_0).sent(), a(1, 1, BAD_SHAPE_CODE).hints(ME_0).sent()]);
    // What slice 1 leaves out: `bad-shape` on a first send; on a resend,
    // and on a marked write's first send, no answer.
    let left = [
        W { guard: G::LeftOut, stream: 8, ..w(2, 0, 1) },
        W { guard: G::LeftOut, stream: 9, copy: 1, ..w(3, 0, 1) },
        W { guard: G::LeftOut, marked: true, stream: 10, ..w(4, 0, 1) },
    ];
    assert_eq!(t.send(1, &left), [a(1, 2, LEFT_OUT_AS).hints(ME_0).sent()]);
    assert_eq!(t.proposed(), []);
    t.done();
}

/// `shape-rule.2` read through Node's own door (crates/kernel/DESIGN.md 2.5):
/// Node seals and proposes each step's batch, and the judge of a later step
/// reads it back from the copy's Raft log (`Log::view`, `Drive::held`,
/// `Node::step_judged`), before the durable mark, so before any commit or
/// apply. A field write below a number is refused `bad-shape`; on an array,
/// an append at its length is taken and the array kept, an index past its end
/// or a name refused; first on keys in the overlay, then on a placed row past
/// its applied version. Every answer goes at the commit.
#[test]
fn n_judge_reads_shape_rule_2_through_the_batches_raft_holds() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.client(1);
    // Row `r` a number, row `q` an array of two: each sealed and proposed
    // in its own step, neither durable.
    let at = |ask: u64, stream: u64, row: &'static str| W { stream, row, ..w(ask, 0, 1) };
    assert_eq!(t.send(1, &[W { value: 5, ..at(0, 6, "r") }]), []);
    assert_eq!(t.send(1, &[W { items: 2, ..at(1, 7, "q") }]), []);
    assert_eq!(t.proposed().len(), 1, "each step seals and proposes its batch");
    let below = |ask: u64, stream: u64, row: &'static str, field: &'static str| W {
        field: Some(field),
        ..at(ask, stream, row)
    };
    let asks = [
        below(2, 8, "r", "f"),
        below(3, 9, "q", "2"),
        below(4, 10, "q", "3"),
        below(5, 11, "q", "5"),
        below(6, 12, "q", "x"),
    ];
    assert_eq!(t.send(1, &asks), [], "every answer waits for the commit");
    let sent = t.commits(0);
    assert_eq!(
        sent,
        [
            a(1, 0, DONE).version(1).hints(ME_0).sent(),
            a(1, 1, DONE).version(2).hints(ME_0).sent(),
            a(1, 2, BAD_SHAPE_CODE).hints(ME_0).sent(),
            a(1, 3, DONE).version(3).hints(ME_0).sent(),
            a(1, 4, DONE).version(4).hints(ME_0).sent(),
            a(1, 5, BAD_SHAPE_CODE).hints(ME_0).sent(),
            a(1, 6, BAD_SHAPE_CODE).hints(ME_0).sent(),
        ]
    );
    // Applied, each row has its place. Row `r` set to an array, past its
    // applied version, sealed; then below it, in a later step.
    assert_eq!(t.send(1, &[W { items: 1, ..at(7, 13, "r") }]), []);
    assert_eq!(t.send(1, &[below(8, 14, "r", "1"), below(9, 15, "r", "f")]), []);
    let sent = t.commits(0);
    assert_eq!(
        sent,
        [
            a(1, 7, DONE).version(5).hints(ME_0).sent(),
            a(1, 8, DONE).version(6).hints(ME_0).sent(),
            a(1, 9, BAD_SHAPE_CODE).hints(ME_0).sent(),
        ]
    );
    t.done();
}

/// A loss answers `unknown`. A batch Raft drops past its dial of bytes
/// not yet committed, with no transfer under way, answers `no-leader`. A
/// write during a transfer is refused `moved` at the route, naming the
/// target, so Raft drops no batch for one (the raft-door table's D11).
#[test]
fn n_refuse_a_loss_answers_unknown_and_a_drop_no_leader() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.client(1);
    assert_eq!(t.send(1, &[w(0, 0, 1)]), []);
    assert_eq!(t.lose(0), [a(1, 0, UNKNOWN).hints(NONE).sent()]);
    t.done();
    let mut t = T::made(&NodeOpts { consensus: kernel::Dials { uncommitted: 1, ..peers::DIALS }, ..OPTS });
    assert_eq!(t.open(NAME), 1);
    t.gain(0, 1);
    t.client(1);
    assert_eq!(t.send(1, &[w(1, 0, 1)]), []);
    assert_eq!(t.proposed().len(), 1);
    assert_eq!(t.send(1, &[W { stream: 6, ..w(2, 0, 1) }]), [a(1, 2, NO_LEADER).hints(ME_0).sent()]);
    assert_eq!(t.proposed(), []);
    t.done();
}

/// A seal held over two steps (spec/SHELL.md 2.2) whose second step is a
/// peer's vote: that step seals the write's batch before the loss is
/// stepped, and Raft drops it, as a copy that leads no more drops every
/// batch. The loss answered the write `unknown`, so the drop after it
/// changes nothing (DESIGN 2.7), and the next term seals afresh.
#[test]
fn n_refuse_a_seal_held_past_a_loss_answers_unknown_once() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.client(1);
    t.node.hold(&mut t.tape);
    assert_eq!(t.send(1, &[w(0, 0, 1)]), []);
    assert_eq!(t.proposed(), [], "the held step seals nothing");
    assert_eq!(t.lose(0), [a(1, 0, UNKNOWN).hints(NONE).sent()]);
    assert_eq!(t.proposed(), [], "a copy that leads no more appends nothing");
    t.gain(0, 3);
    assert_eq!(t.send(1, &[w(1, 0, 1)]), []);
    assert_eq!(t.proposed().len(), 1);
    t.done();
}

/// `Node::leads` says whether some copy here leads, for the shell's
/// wake's window (spec/SHELL.md 2.2, "The spin"): not before a gain, yes
/// after it, not after a loss, and not once the resource that led closes.
#[test]
fn n_leads_while_a_copy_here_leads() {
    let mut t = T::cluster();
    assert!(!t.node.leads(), "before a gain");
    t.gain(0, 1);
    t.gain(1, 1);
    assert!(t.node.leads(), "both groups lead");
    t.lose(0);
    assert!(t.node.leads(), "group 1 still leads");
    t.lose(1);
    assert!(!t.node.leads(), "after both losses");
    t.gain(1, 3);
    assert!(t.node.leads(), "a later term");
    t.step(NodeIn::Line(LineCall::Close { resource: 1 }));
    assert!(!t.node.leads(), "the resource that led is closed");
    t.done();
}

#[cfg(feature = "switch")]
#[test]
fn n1_route_forward_1_off_bites() {
    bites("route-forward.1", "nodes::route::n_refuse_with_no_leader_known_at_once");
}

#[cfg(feature = "switch")]
#[test]
fn n5_slot_table_3_off_bites() {
    bites("slot-table.3", "nodes::route::n_refuse_the_judge_s_refusals_go_out");
}

#[test]
fn r05_slots_2047_and_2048_go_to_groups_0_and_1() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.gain(1, 1);
    t.client(1);
    assert_eq!(t.send(1, &[W { part: part_at(2047), ..w(0, 0, 1) }]), []);
    assert_eq!(t.proposed().iter().map(|p| p.0).collect::<Vec<_>>(), [0]);
    assert_eq!(t.send(1, &[W { part: part_at(2048), stream: 6, ..w(1, 0, 1) }]), []);
    assert_eq!(t.proposed().iter().map(|p| p.0).collect::<Vec<_>>(), [1]);
    t.done();
}

#[test]
fn r07_a_batch_carries_the_last_tick_s_wall_clock() {
    let mut t = T::cluster();
    t.tick(5);
    t.gain(0, 1);
    t.client(1);
    assert_eq!(t.send(1, &[w(0, 0, 1)]), []);
    let b = t.proposed().remove(0).1;
    // SHAPES 5.3: length 4, resource 16, group 2, term 8, base 8, time 8.
    assert_eq!(b[38..46], 1_700_000_000_005u64.to_le_bytes());
    t.done();
}

#[test]
fn r15_answers_past_the_frame_cap_go_in_more_frames() {
    let mut t = T::cluster();
    t.client(1);
    let hint = W { kind: AskKind::Hint, ..w(0, 0, 1) };
    let n = 20_000u64;
    let bytes: Vec<u8> = (0..n).flat_map(|k| W { ask: k, ..hint.clone() }.bytes()).collect();
    let sent = t.messages(1, &bytes);
    assert!(t.out.frames.len() >= 2, "{} frames", t.out.frames.len());
    let asks: Vec<u64> = sent
        .iter()
        .map(|s| match s {
            Sent::A(a) => a.ask,
            Sent::Q(_) => panic!("a forward"),
        })
        .collect();
    assert_eq!(asks, (0..n).collect::<Vec<_>>());
    t.done();
}
