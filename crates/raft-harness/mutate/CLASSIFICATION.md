# The mistakes that no test noticed

A run planted one small mistake at a time in `crates/raft/src`. With etcd's 41 files, Go's unit
tests and the crate's own all run, 91 went unseen. Each is read here by hand.

- **E**, equal: it cannot change what the code does in any state the code can reach. The last
  column says why.
- **T**, tested: it can. The last column names the test in [crates/raft/tests/own](../../raft/tests/own/mod.rs)
  that fails with it planted, and was seen to.

40 are E and 51 are T. The run's operators (`rel`, `guard`, `drop`, `eq`) are told at the head
of [mutate.mjs](mutate.mjs), whose `list` shows each mistake whole. Swapped lines are not in this list.

| Mistake | Line before | Class | Why, or the test |
|---|---|---|---|
| confchange/confchange.rs:118:9 drop | `cfg.learners_next = None;` | E | `take()` above has emptied it |
| confchange/confchange.rs:129:9 drop | `cfg.auto_leave = false;` | E | the copy it works on starts with it false (`go_clone`) |
| log_unstable.rs:191:16 guard | `if snapshot.get_metadata_index() == i {` | T | `snapshot::each_snapshot_reaches_the_disk` |
| log_unstable.rs:193:17 drop | `self.snapshot_in_progress = false;` | E | the flag is read only beside a snapshot, and a new one resets it |
| log_unstable.rs:240:15 rel | `if lo > hi {` | E | every caller asks for at least one entry |
| log.rs:154:22 rel | `} else if ci <= self.committed {` | E | the handler takes only entries past the commit index; were one at it, the check below panics too |
| log.rs:161:40 rel | `if ci.wrapping_sub(offset) > len64(&a.entries) {` | E | the entries of a message follow each other, so the conflict is one of them |
| log.rs:231:21 rel | `while index > 0 {` | E | at index 0 the term is 0 or compacted, and the loop returns 0 there |
| log.rs:282:15 rel | `if lo >= hi {` | T | `store::a_copy_with_nothing_to_apply_gives_a_ready` |
| log.rs:376:27 rel | `if self.committed < tocommit {` | E | the same index again changes nothing, and the log always reaches the commit index |
| log.rs:397:36 rel | `if self.applying_ents_size > size {` | E | at equality both branches give 0 |
| log.rs:480:20 guard | `if err == Error::Compacted \|\| err == Error::Unavailable {` | T | `store::a_store_that_can_not_be_read_stops_the_copy` |
| log.rs:480:24 eq | `if err == Error::Compacted \|\| err == Error::Unavailable {` | T | `store::a_store_that_can_not_be_read_stops_the_copy` |
| log.rs:480:51 eq | `if err == Error::Compacted \|\| err == Error::Unavailable {` | T | `store::a_store_that_can_not_be_read_stops_the_copy` |
| log.rs:531:12 guard | `if at.term != 0 && at.index > self.committed && self.matc...` | E | a leader's term is at least 1 |
| log.rs:597:15 rel | `if hi <= self.unstable.offset {` | E | at equality the unstable part is empty |
| log.rs:610:17 rel | `if size >= max_size {` | E | no entry has size 0, so the check below refuses the next one |
| log.rs:617:12 guard | `if unstable.len() == 1 && size + ents_size(unstable) > ma...` | E | two or more entries never pass the limit (`limit_size`) |
| quorum/joint.rs:66:17 rel | `if idx0 < idx1 {` | E | at equality both branches give the same index |
| quorum/majority.rs:170:44 rel | `let srt: &mut [u64] = if stk.len() >= n {` | E | only picks the heap over the stack, for 7 voters |
| raft.rs:334:32 rel | `if self.heartbeat_tick <= 0 {` | T | `store::settings_that_can_not_work_are_refused` |
| raft.rs:338:31 rel | `if self.election_tick <= self.heartbeat_tick {` | T | `store::settings_that_can_not_work_are_refused` |
| raft.rs:354:35 rel | `if self.max_inflight_msgs <= 0 {` | T | `store::settings_that_can_not_work_are_refused` |
| raft.rs:358:13 drop | `self.max_inflight_bytes = noLimit;` | E | the window reads 0 as no limit too |
| raft.rs:575:8 guard | `if !is_empty_hard_state(hs.as_ref()) {` | T | `store::a_copy_starts_from_a_snapshot_with_an_empty_hard_state` |
| raft.rs:604:19 eq | `self.lead != NONE` | E | nothing calls it |
| raft.rs:670:47 guard | `if m.get_type() != pb::MsgProp && m.get_type() != pb::Msg...` | T | `leader::a_forwarded_read_outlives_an_election` |
| raft.rs:815:20 guard | `if err == Error::SnapshotTemporarilyUnavailable {` | T | `store::a_store_that_can_not_be_read_stops_the_copy` |
| raft.rs:815:24 eq | `if err == Error::SnapshotTemporarilyUnavailable {` | T | `leader::a_leader_waits_for_a_snapshot_that_is_not_made_yet` |
| raft.rs:913:42 guard | `if self.trk.config.auto_leave && new_applied >= self.pend...` | T | `leader::a_new_leader_ends_a_joint_configuration_once` |
| raft.rs:961:9 drop | `self.election_elapsed = 0;` | T | `election::a_new_leader_has_a_whole_timeout_to_hear_its_peers` |
| raft.rs:962:9 drop | `self.heartbeat_elapsed = 0;` | T | `leader::a_leader_beats_once_an_interval` |
| raft.rs:984:9 drop | `self.uncommitted_size = 0;` | T | `leader::a_leader_that_leads_again_has_all_its_room` |
| raft.rs:985:9 drop | `self.read_only = ReadOnly::new(self.read_only.option);` | T | `leader::a_read_of_an_older_reign_is_never_answered` |
| raft.rs:1037:12 guard | `if self.promotable() && self.past_election_timeout() {` | T | `election::a_learner_that_lost_its_leader_votes_at_any_time` |
| raft.rs:1054:16 guard | `if self.check_quorum {` | T | `election::a_leader_without_check_quorum_stays_in_silence` |
| raft.rs:1064:16 guard | `if self.state == StateType::StateLeader && self.lead_tran...` | E | a leader that stepped down has dropped the hand-over (`reset`) |
| raft.rs:1064:56 guard | `if self.state == StateType::StateLeader && self.lead_tran...` | E | ending no hand-over does nothing |
| raft.rs:1073:12 guard | `if self.heartbeat_elapsed >= self.heartbeat_timeout {` | T | `leader::a_leader_beats_once_an_interval` |
| raft.rs:1074:13 drop | `self.heartbeat_elapsed = 0;` | T | `leader::a_leader_beats_once_an_interval` |
| raft.rs:1099:9 drop | `self.tick = TickFn::Election;` | E | every role before it ticks elections already |
| raft.rs:1115:9 drop | `self.tick = TickFn::Election;` | E | every role before it ticks elections already |
| raft.rs:1184:34 rel | `if self.raft_log.applied >= self.raft_log.committed {` | E | at equality the scan is empty |
| raft.rs:1392:20 guard | `if m.get_index() != 0 {` | T | `snapshot::a_late_answer_for_a_snapshot_is_not_logged_as_lost_entries` |
| raft.rs:1509:25 drop | `self.election_elapsed = 0;` | T | `election::a_voter_waits_a_whole_timeout_for_the_one_it_chose` |
| raft.rs:1561:24 guard | `if id != self_id {` | T | `election::a_quiet_leader_with_one_peer_down_keeps_its_place` |
| raft.rs:1850:35 guard | `} else if pr.state == tracker::StateType::StateReplicate {` | E | what is left is the snapshot state, whose window is empty |
| raft.rs:1955:20 guard | `if self.pr(from).state == tracker::StateType::StateReplic...` | T | `leader::an_unreachable_peer_still_waits_for_its_snapshot` |
| raft.rs:1999:17 drop | `self.election_elapsed = 0;` | T | `leader::a_hand_over_waits_for_a_slow_copy` |
| raft.rs:2100:17 drop | `self.election_elapsed = 0;` | T | `election::a_follower_does_not_stand_while_it_hears_its_leader` |
| raft.rs:2105:17 drop | `self.election_elapsed = 0;` | T | `election::a_follower_does_not_stand_while_it_hears_its_leader` |
| raft.rs:2110:17 drop | `self.election_elapsed = 0;` | T | `election::a_follower_does_not_stand_while_it_hears_its_leader` |
| raft.rs:2316:20 guard | `if *id == self.id {` | T | `snapshot::a_copy_takes_no_snapshot_that_leaves_it_out` |
| raft.rs:2316:24 eq | `if *id == self.id {` | T | `snapshot::a_copy_takes_no_snapshot_that_leaves_it_out` |
| raft.rs:2351:9 drop | `self.trk = tracker::ProgressTracker::make(self.trk.max_in...` | T | `snapshot::a_snapshot_s_group_replaces_the_old_one` |
| raft.rs:2428:40 guard | `if (!ok \|\| self.is_learner) && self.state == StateType::S...` | T | `election::a_learner_keeps_its_leader_through_a_change` |
| raft.rs:2466:12 guard | `if !t_ok && self.lead_transferee != 0 {` | T | `leader::a_hand_over_waits_for_a_slow_copy` |
| raft.rs:2466:21 guard | `if !t_ok && self.lead_transferee != 0 {` | E | ending no hand-over does nothing |
| raft.rs:2559:12 guard | `if s > self.uncommitted_size {` | T | `leader::room_comes_back_only_for_what_was_applied` |
| raft.rs:2559:14 rel | `if s > self.uncommitted_size {` | E | at equality both branches give 0 |
| raft.rs:2563:13 drop | `self.uncommitted_size = 0;` | T | `leader::entries_of_an_older_term_leave_no_room_taken` |
| rawnode.rs:183:9 drop | `rd.snapshot = None;` | T | `snapshot::a_kept_ready_gives_a_snapshot_once` |
| rawnode.rs:193:12 guard | `if r.raft_log.has_next_unstable_snapshot() {` | E | `next_unstable_snapshot` checks the same |
| rawnode.rs:196:12 guard | `if !r.read_states.is_empty() {` | E | copies an empty list |
| rawnode.rs:232:12 guard | `if !is_empty_hard_state(rd.hard_state.as_ref()) {` | E | a hard state that is there differs from the last, and one never goes back to empty |
| rawnode.rs:237:12 guard | `if !rd.read_states.is_empty() {` | E | clears an empty list |
| rawnode.rs:291:12 guard | `if !is_empty_hard_state(Some(&hard_st)) && !is_hard_state...` | E | a hard state never goes back to empty, so an empty one equals the last |
| rawnode.rs:345:16 guard | `if pr.is_learner {` | T | `leader::with_progress_tells_learners_from_voters` |
| rawnode.rs:346:17 drop | `typ = ProgressType::ProgressTypeLearner;` | T | `leader::with_progress_tells_learners_from_voters` |
| rawnode.rs:350:13 drop | `p.inflights = tracker::Inflights::default();` | T | `leader::with_progress_tells_learners_from_voters` |
| rawnode.rs:362:26 eq | `let rej = status == SnapshotStatus::SnapshotFailure;` | T | `leader::a_failed_snapshot_is_sent_again` |
| rawnode.rs:450:8 guard | `if !is_empty_hard_state(rd.hard_state.as_ref()) {` | E | as at 232; the `if let` below covers the absent one |
| rawnode.rs:464:8 guard | `if !is_empty_snap(rd.snapshot.as_ref()) {` | E | copies an absent snapshot; one that is there has an index above 0 |
| rawnode.rs:465:9 drop | `m.snapshot = rd.snapshot.clone();` | T | `snapshot::each_snapshot_reaches_the_disk` |
| rawnode.rs:582:8 guard | `if !is_empty_snap(rd.snapshot.as_ref()) {` | E | copies an absent snapshot; one that is there has an index above 0 |
| read_only.rs:71:12 guard | `if !ctx.is_empty() {` | E | both callers pass a context that is not empty |
| read_only.rs:87:32 rel | `if new_confirmed_reads <= self.confirmed_reads {` | E | at equality it takes 0 reads off the list |
| storage.rs:190:38 rel | `if ms_index != 0 && ms_index >= snap_index {` | T | `snapshot::a_store_takes_a_snapshot_once` |
| storage.rs:213:14 rel | `if i <= self.snapshot.get_metadata_index() {` | T | `snapshot::a_store_takes_a_snapshot_once` |
| storage.rs:274:18 rel | `if first > entries[0].get_index() {` | E | at equality it cuts nothing |
| storage.rs:279:12 guard | `if len64(&self.ents) > offset {` | T | `store::a_store_takes_no_entries_past_a_hole` |
| storage.rs:279:30 rel | `if len64(&self.ents) > offset {` | E | at equality both branches only append |
| storage.rs:282:19 guard | `} else if len64(&self.ents) == offset {` | T | `store::a_store_takes_no_entries_past_a_hole` |
| tracker/inflights.rs:75:12 guard | `if next >= len64(&self.buffer) {` | T | `store::a_window_takes_no_more_room_than_it_uses` |
| tracker/inflights.rs:90:28 rel | `} else if new_size > self.size {` | E | at equality it sets the same size |
| tracker/inflights.rs:146:9 drop | `self.start = 0;` | T | `store::a_window_takes_no_more_room_than_it_uses` |
| tracker/progress.rs:148:12 guard | `if self.state == StateType::StateSnapshot {` | E | outside the snapshot state the pending snapshot is 0, so the larger is the same |
| tracker/progress.rs:156:9 drop | `self.sent_commit = min(self.sent_commit, self.next.wrappi...` | T | `leader::a_lost_commit_index_is_sent_again` |
| tracker/progress.rs:213:54 rel | `index > self.sent_commit && self.sent_commit < self.next....` | T | `leader::a_full_window_gets_no_message_for_a_commit_index_alone` |
| tracker/progress.rs:258:13 drop | `self.sent_commit = min(self.sent_commit, self.next.wrappi...` | E | its one caller goes on to `become_probe`, which makes the same cut |
| tracker/progress.rs:274:9 drop | `self.sent_commit = min(self.sent_commit, self.next.wrappi...` | T | `leader::a_lost_commit_index_is_sent_again_after_a_late_refusal` |
