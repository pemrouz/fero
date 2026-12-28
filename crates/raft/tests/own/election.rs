// Licensed under the Apache License, Version 2.0.

//! Who votes, who stands, and when.

use super::{add_learner, at, disk, sent_to, Copy};
use crate::go_tests::common::{index_terms, msg};
use crate::raft::StateType::{StateFollower, StateLeader};
use crate::raftpb as pb;
use crate::seeded;
use alloc::vec::Vec;

/// `raft-term-vote.9`: a copy votes only for a log at least as up to date as
/// its own. A vote for a shorter one could elect a leader that lacks an entry
/// the group has committed, and lose it.
#[test]
fn a_vote_goes_only_to_a_log_as_up_to_date_as_its_own() {
    // The voter's log ends at index 3 of term 2. (last term, last index, granted)
    let rows = [(2, 3, true), (2, 4, true), (3, 1, true), (2, 2, false), (1, 9, false), (0, 0, false)];
    for ask in [pb::MsgVote, pb::MsgPreVote] {
        for (log_term, index, granted) in rows {
            let d = disk(&[1, 2, 3], &[]);
            d.kept.ms().append(&index_terms(1, &[1, 2, 2])).unwrap();
            d.kept.ms().set_hard_state(Some(pb::HardState { term: Some(2), ..Default::default() })).unwrap();
            let mut c = Copy::new(1, d, |_| ());
            let m = pb::Message { log_term: Some(log_term), index: Some(index), ..msg(2, 1, ask) };
            let out = c.hear(at(4, m));
            assert_eq!(1, out.len());
            assert_eq!(!granted, out[0].get_reject(), "{ask} from a log that ends at {index} of term {log_term}");
            assert_eq!(if granted && ask == pb::MsgVote { 2 } else { 0 }, c.node.raft.vote);
        }
    }
}

/// `raft-term-vote.3`: each election timeout has a random part, so two copies
/// rarely stand at once. If they always did, each would vote for itself, and
/// the group would never have a leader.
#[test]
fn two_copies_rarely_stand_at_once() {
    let mut copies = [1, 2].map(|id| Copy::of_three(id, |c| c.rand = seeded::source(id)));
    let mut ties = 0;
    for _ in 0..200 {
        // Both hear copy 3 lead in a new term, and then nothing.
        let term = copies.iter().map(Copy::term).max().unwrap() + 1;
        for (id, c) in (1..).zip(&mut copies) {
            c.hear(at(term, msg(3, id, pb::MsgHeartbeat)));
        }
        let stood = (1..=20).find_map(|_| {
            let n = copies.iter_mut().map(|c| c.tick(1)).filter(|out| !out.is_empty()).count();
            (n > 0).then_some(n)
        });
        ties += usize::from(stood.unwrap() == 2);
    }
    // One in ten is what chance gives.
    assert!(ties < 50, "both stood at once in {ties} of 200 elections");
}

/// Entries, a heartbeat and a snapshot each say that the leader lives. A
/// follower that did not count one would depose a leader it still hears.
#[test]
fn a_follower_does_not_stand_while_it_hears_its_leader() {
    for word in [pb::MsgApp, pb::MsgHeartbeat, pb::MsgSnap] {
        let mut c = Copy::of_three(2, |_| ());
        c.hear(at(1, msg(1, 2, word)));
        c.node.set_randomized_election_timeout(10);
        for _ in 0..3 {
            c.tick(9);
            c.hear(at(1, msg(1, 2, word)));
        }
        assert_eq!((StateFollower, 1), (c.state(), c.term()), "{word}");
    }
}

/// A copy that has just voted gives the winner a whole timeout to be heard.
/// Else it would stand itself, and take the group from the leader it chose.
#[test]
fn a_voter_waits_a_whole_timeout_for_the_one_it_chose() {
    let d = disk(&[1, 2, 3], &[]);
    d.kept.ms().append(&index_terms(1, &[1])).unwrap();
    let mut c = Copy::new(2, d, |_| ());
    // Copy 3 lacks the entry, so it gets no vote, but its term is taken.
    assert!(c.hear(at(2, msg(3, 2, pb::MsgVote)))[0].get_reject());
    c.node.set_randomized_election_timeout(10);
    c.tick(9);
    let ask = pb::Message { log_term: Some(1), index: Some(1), ..msg(1, 2, pb::MsgVote) };
    assert!(!c.hear(at(2, ask))[0].get_reject());
    assert!(c.tick(9).is_empty());
    assert_eq!((StateFollower, 2), (c.state(), c.term()));
}

/// A learner may be a voter that does not know it yet, so its vote may be the
/// one an election needs. Once its leader has been silent for a timeout, it
/// answers whoever asks, however long the silence.
#[test]
fn a_learner_that_lost_its_leader_votes_at_any_time() {
    for silent in 10..=30 {
        let mut c = Copy::new(3, disk(&[1, 2], &[3]), |c| c.check_quorum = true);
        c.hear(at(1, msg(1, 3, pb::MsgHeartbeat)));
        c.node.set_randomized_election_timeout(10);
        c.tick(silent);
        let out = c.hear(at(2, msg(2, 3, pb::MsgVote)));
        assert_eq!(1, out.len(), "no answer after {silent} ticks");
        assert!(!out[0].get_reject());
    }
}

/// Votes may come late. The winner still has a whole timeout to hear from its
/// peers before it doubts its quorum, or a slow group would keep no leader.
#[test]
fn a_new_leader_has_a_whole_timeout_to_hear_its_peers() {
    let mut c = Copy::of_three(1, |c| c.check_quorum = true);
    c.node.campaign().unwrap();
    c.run();
    c.node.set_randomized_election_timeout(20);
    c.tick(9);
    c.hear(at(1, msg(2, 1, pb::MsgVoteResp)));
    c.tick(9);
    assert_eq!(StateLeader, c.state());
    c.tick(1);
    assert_eq!(StateFollower, c.state());
}

/// A leader counts itself in its quorum. If it did not, a group of three with
/// one copy down and nothing to write would lose its leader again and again.
#[test]
fn a_quiet_leader_with_one_peer_down_keeps_its_place() {
    let mut c = Copy::of_three(1, |c| c.check_quorum = true);
    c.win();
    c.ack(2, 1);
    for tick in 1..=50 {
        c.tick(1);
        c.beat_back(2, None);
        assert_eq!(StateLeader, c.state(), "at tick {tick}");
    }
}

/// Without `check_quorum` a leader that hears nobody stays: that is the
/// setting's one meaning.
#[test]
fn a_leader_without_check_quorum_stays_in_silence() {
    let mut c = Copy::of_three(1, |_| ());
    c.win();
    c.tick(50);
    assert_eq!((StateLeader, 1), (c.state(), c.term()));
}

/// A change of the group is no news of the leader to a copy that stays a
/// learner. If it forgot its leader there, a write sent to it would be lost.
#[test]
fn a_learner_keeps_its_leader_through_a_change() {
    let mut c = Copy::new(3, disk(&[1, 2], &[3]), |c| c.step_down_on_removal = true);
    c.hear(at(1, msg(1, 3, pb::MsgHeartbeat)));
    c.node.apply_conf_change(&add_learner(4));
    let out = c.propose(b"a").unwrap();
    assert_eq!([pb::MsgProp], *sent_to(1, &out).iter().map(|m| m.get_type()).collect::<Vec<_>>());
}
