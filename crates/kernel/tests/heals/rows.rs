//! The rows of growth and healing, each named for what it holds. The ids
//! that turn a row red when switched off are named in
//! `tests/heal.rs`.

use kernel::members::{FULL, RETIRING};

use super::*;

/// Every row, by name.
pub const ROWS: Table = &[
    // Growth (HEAL 2.4).
    ("growth_sends_a_first_placement_of_three", growth_sends_a_first_placement_of_three),
    ("growth_places_every_machine_while_fewer_than_three", growth_places_every_machine_while_fewer_than_three),
    ("growth_waits_for_the_groups_record", growth_waits_for_the_groups_record),
    ("a_first_placement_is_asked_again_only_after_a_while", a_first_placement_is_asked_again_only_after_a_while),
    ("the_records_longer_placement_goes_into_the_log", the_records_longer_placement_goes_into_the_log),
    ("once_placed_growth_writes_the_log", once_placed_growth_writes_the_log),
    ("growth_keeps_its_voters_before_its_picks", growth_keeps_its_voters_before_its_picks),
    ("growth_places_picks_before_a_retiring_voter", growth_places_picks_before_a_retiring_voter),
    ("growth_keeps_a_retiring_voter_while_no_pick_stands_in", growth_keeps_a_retiring_voter_while_no_pick_stands_in),
    ("growth_dials_a_spare_it_cannot_pick", growth_dials_a_spare_it_cannot_pick),
    ("growth_adds_each_placed_machine_as_a_learner", growth_adds_each_placed_machine_as_a_learner),
    (
        "growth_adds_the_second_learner_while_the_first_catches_up",
        growth_adds_the_second_learner_while_the_first_catches_up,
    ),
    ("one_voter_waits_for_both_learners", one_voter_waits_for_both_learners),
    (
        "one_voter_promotes_both_ready_learners_in_one_joint_change",
        one_voter_promotes_both_ready_learners_in_one_joint_change,
    ),
    ("a_joint_config_proposes_nothing_until_raft_leaves_it", a_joint_config_proposes_nothing_until_raft_leaves_it),
    ("two_voters_promote_the_second", two_voters_promote_the_second),
    ("a_two_machine_resource_promotes_its_one_learner", a_two_machine_resource_promotes_its_one_learner),
    ("a_third_machine_known_keeps_one_voter", a_third_machine_known_keeps_one_voter),
    ("a_host_not_started_keeps_one_voter_until_it_is_gone", a_host_not_started_keeps_one_voter_until_it_is_gone),
    ("two_voters_step_back_while_a_gone_machine_is_listed", two_voters_step_back_while_a_gone_machine_is_listed),
    (
        "two_voters_rest_once_the_gone_machine_is_no_longer_listed",
        two_voters_rest_once_the_gone_machine_is_no_longer_listed,
    ),
    ("a_gone_voter_is_never_made_a_learner", a_gone_voter_is_never_made_a_learner),
    ("one_voter_waits_while_a_listing_counts_a_gone_machine", one_voter_waits_while_a_listing_counts_a_gone_machine),
    (
        "one_voter_promotes_alone_once_a_placed_machine_is_gone_for_good",
        one_voter_promotes_alone_once_a_placed_machine_is_gone_for_good,
    ),
    ("a_gone_placed_machine_still_listed_keeps_one_voter", a_gone_placed_machine_still_listed_keeps_one_voter),
    ("a_promotion_held_back_waits_on_no_answer", a_promotion_held_back_waits_on_no_answer),
    ("a_two_machine_resource_rests_at_two_voters", a_two_machine_resource_rests_at_two_voters),
    ("a_gone_learner_is_dropped", a_gone_learner_is_dropped),
    ("two_voters_grow_again_when_a_machine_comes", two_voters_grow_again_when_a_machine_comes),
    ("growth_walks_from_one_voter_to_three", growth_walks_from_one_voter_to_three),
    // Healing (HEAL 2.5).
    ("a_gone_voters_place_goes_to_a_pick", a_gone_voters_place_goes_to_a_pick),
    ("the_pick_takes_the_gone_machines_place", the_pick_takes_the_gone_machines_place),
    ("a_retiring_machines_place_goes_to_a_pick", a_retiring_machines_place_goes_to_a_pick),
    ("a_pick_among_one_copy_and_five_takes_the_one_with_one", a_pick_among_one_copy_and_five_takes_the_one_with_one),
    ("a_pick_of_equal_copies_takes_the_most_room", a_pick_of_equal_copies_takes_the_most_room),
    ("a_pick_takes_a_listed_machine_before_one_never_listed", a_pick_takes_a_listed_machine_before_one_never_listed),
    ("a_pick_of_equal_loads_takes_the_lower_peer", a_pick_of_equal_loads_takes_the_lower_peer),
    ("a_pick_passes_over_a_retiring_machine", a_pick_passes_over_a_retiring_machine),
    ("a_pick_passes_over_a_machine_with_no_allowed_hash", a_pick_passes_over_a_machine_with_no_allowed_hash),
    (
        "a_pick_passes_over_a_machine_that_says_another_hash_since",
        a_pick_passes_over_a_machine_that_says_another_hash_since,
    ),
    ("a_pick_passes_over_a_machine_not_reached", a_pick_passes_over_a_machine_not_reached),
    ("a_pick_passes_over_a_full_machine", a_pick_passes_over_a_full_machine),
    ("a_spare_known_only_by_the_directory_is_dialled", a_spare_known_only_by_the_directory_is_dialled),
    ("a_dial_waits_its_time", a_dial_waits_its_time),
    ("the_least_lately_dialled_spare_is_dialled", the_least_lately_dialled_spare_is_dialled),
    ("with_no_spare_three_voters_rest", with_no_spare_three_voters_rest),
    ("a_placed_machine_with_no_allowed_hash_gives_its_place", a_placed_machine_with_no_allowed_hash_gives_its_place),
    ("the_placed_machine_is_added_as_a_learner", the_placed_machine_is_added_as_a_learner),
    ("a_placed_machine_not_reached_is_dialled_before_its_add", a_placed_machine_not_reached_is_dialled_before_its_add),
    ("the_dial_before_an_add_waits_its_time", the_dial_before_an_add_waits_its_time),
    ("a_learner_behind_the_commit_waits", a_learner_behind_the_commit_waits),
    ("a_learner_answers_now_for_two_heartbeat_intervals", a_learner_answers_now_for_two_heartbeat_intervals),
    ("a_full_learner_does_not_answer_now", a_full_learner_does_not_answer_now),
    ("a_refused_append_raises_no_match", a_refused_append_raises_no_match),
    ("a_retiring_learners_place_goes_to_a_pick", a_retiring_learners_place_goes_to_a_pick),
    ("a_retiring_learner_is_not_promoted", a_retiring_learner_is_not_promoted),
    ("a_ready_learner_goes_from_three_voters_to_four", a_ready_learner_goes_from_three_voters_to_four),
    ("four_voters_remove_the_gone_one", four_voters_remove_the_gone_one),
    ("four_voters_remove_the_one_the_placement_leaves_out", four_voters_remove_the_one_the_placement_leaves_out),
    ("a_surplus_removal_waits_for_the_others", a_surplus_removal_waits_for_the_others),
    ("three_voters_keep_a_voter_the_placement_leaves_out", three_voters_keep_a_voter_the_placement_leaves_out),
    ("four_voters_promote_no_learner", four_voters_promote_no_learner),
    ("a_gone_voter_goes_before_a_gone_learner", a_gone_voter_goes_before_a_gone_learner),
    ("the_leader_is_never_removed", the_leader_is_never_removed),
    ("the_leader_is_never_made_a_learner", the_leader_is_never_made_a_learner),
    ("two_groups_keep_no_standby", two_groups_keep_no_standby),
    ("one_group_keeps_no_standby", one_group_keeps_no_standby),
    ("a_healthy_group_rests", a_healthy_group_rests),
    ("a_tick_at_rest_gives_nothing", a_tick_at_rest_gives_nothing),
    ("nothing_goes_into_the_log_while_a_change_is_in_flight", nothing_goes_into_the_log_while_a_change_is_in_flight),
    ("a_gain_counts_the_log_as_in_flight", a_gain_counts_the_log_as_in_flight),
    ("a_dropped_change_is_asked_again", a_dropped_change_is_asked_again),
    ("a_step_after_a_change_waits_for_its_index", a_step_after_a_change_waits_for_its_index),
    ("each_change_for_the_log_is_in_flight_until_told", each_change_for_the_log_is_in_flight_until_told),
    ("a_second_gain_forgets_the_answers", a_second_gain_forgets_the_answers),
    // Hints (HEAL 2.6, healing's half).
    ("a_gone_hint_heals_at_once", a_gone_hint_heals_at_once),
    ("a_gone_hint_for_a_machine_linked_is_passed_over", a_gone_hint_for_a_machine_linked_is_passed_over),
    ("a_gone_hint_stays_stale_after_its_link_came", a_gone_hint_stays_stale_after_its_link_came),
    ("a_place_hint_is_written", a_place_hint_is_written),
    ("a_place_hint_is_dropped_once_stored", a_place_hint_is_dropped_once_stored),
    ("a_place_hint_naming_a_machine_twice_is_dropped", a_place_hint_naming_a_machine_twice_is_dropped),
    ("a_place_hint_waits_while_a_change_is_in_flight", a_place_hint_waits_while_a_change_is_in_flight),
    // The group's record (HEAL 2.2, `meta-directory.1`).
    ("a_record_behind_the_config_is_written_again", a_record_behind_the_config_is_written_again),
    ("a_record_behind_the_placement_is_written_again", a_record_behind_the_placement_is_written_again),
    ("a_record_ahead_of_the_applied_config_waits", a_record_ahead_of_the_applied_config_waits),
    ("a_record_ask_is_sent_again_only_after_a_while", a_record_ask_is_sent_again_only_after_a_while),
    ("the_record_is_written_while_a_change_is_in_flight", the_record_is_written_while_a_change_is_in_flight),
    // The page's model, and the rest.
    ("the_step_follows_the_pages_model", the_step_follows_the_pages_model),
    ("a_server_hosts_does_not_name_first_heals", a_server_hosts_does_not_name_first_heals),
    ("the_step_follows_the_pages_model_on_a_table_of_hosts", the_step_follows_the_pages_model_on_a_table_of_hosts),
    ("the_pages_safety_properties_hold_on_drawn_runs", the_pages_safety_properties_hold_on_drawn_runs),
    ("a_step_at_rest_stays_at_rest_as_time_passes", a_step_at_rest_stays_at_rest_as_time_passes),
];

// Growth.

fn growth_sends_a_first_placement_of_three() -> Result<(), String> {
    expect(&founding().with(B, UP).with(C, UP), Got::First(vec![A, B, C]))
}

fn growth_places_every_machine_while_fewer_than_three() -> Result<(), String> {
    expect(&founding().with(B, UP), Got::First(vec![A, B]))
}

fn growth_waits_for_the_groups_record() -> Result<(), String> {
    expect(&W { record: None, ..founding() }.with(B, UP).with(C, UP), Got::Rest)
}

fn a_first_placement_is_asked_again_only_after_a_while() -> Result<(), String> {
    let mut b = founding().with(B, UP).with(C, UP).build();
    same("the first step", b.step(NOW), Got::First(vec![A, B, C]))?;
    same("a step soon after", b.step(NOW + AGAIN - 1), Got::Wait)?;
    same("a tick soon after", b.tick(NOW + AGAIN - 1), Got::Wait)?;
    same("a step a dial's time after", b.step(NOW + AGAIN), Got::First(vec![A, B, C]))
}

fn the_records_longer_placement_goes_into_the_log() -> Result<(), String> {
    let w = W { record: Some(updated(&[A], &[], &[A, C, B], 2)), ..founding() };
    expect(&w, Got::Place(vec![A, C, B]))
}

fn once_placed_growth_writes_the_log() -> Result<(), String> {
    let w = W {
        voters: vec![A],
        placement: vec![A, B],
        placed_at: 3,
        applied: 3,
        commit: 3,
        record: Some(updated(&[A], &[], &[A, B], 3)),
        ..founding()
    };
    expect(&w.with(C, UP), Got::Place(vec![A, B, C]))
}

fn growth_keeps_its_voters_before_its_picks() -> Result<(), String> {
    // B is a voter the placement leaves out, and the busiest: it is kept,
    // then C is picked.
    let w = W { voters: vec![A, B], config_at: 2, applied: 2, commit: 2, ..founding() };
    expect(&w.load(B, 9, 0).with(C, UP), Got::First(vec![A, B, C]))
}

fn growth_places_picks_before_a_retiring_voter() -> Result<(), String> {
    // B is a voter the placement leaves out and says it is retiring: C and
    // D stand in for it, and a placement that named it would be replaced
    // at the next step.
    let w = W { voters: vec![A, B], config_at: 2, applied: 2, commit: 2, ..founding() };
    expect(&w.says(B, RETIRING).with(C, UP).with(D, UP), Got::First(vec![A, C, D]))
}

fn growth_keeps_a_retiring_voter_while_no_pick_stands_in() -> Result<(), String> {
    // Only C stands in: B, retiring, still takes the third place.
    let w = W { voters: vec![A, B], config_at: 2, applied: 2, commit: 2, ..founding() };
    expect(&w.says(B, RETIRING).with(C, UP), Got::First(vec![A, C, B]))
}

fn growth_dials_a_spare_it_cannot_pick() -> Result<(), String> {
    expect(&founding().st(B, St::Listed), Got::Dial(B))
}

/// A group of one voter, `A`, placed on `A`, `B` and `C`, its record the
/// same: growth's state once its first placement is taken.
fn grown() -> W {
    W {
        voters: vec![A],
        placement: vec![A, B, C],
        placed_at: 3,
        config_at: 1,
        applied: 3,
        commit: 3,
        record: Some(updated(&[A], &[], &[A, B, C], 3)),
        ..founding()
    }
}

fn growth_adds_each_placed_machine_as_a_learner() -> Result<(), String> {
    expect(&grown(), Got::Learner(B))
}

fn growth_adds_the_second_learner_while_the_first_catches_up() -> Result<(), String> {
    let w = W { learners: vec![B], config_at: 4, applied: 4, commit: 4, ..grown() }.answer(B, 2, Some(0));
    expect(&w, Got::Learner(C))
}

/// One voter and two placed learners, `B` ready and `C` behind.
fn one_voter_two_learners() -> W {
    W {
        learners: vec![B, C],
        config_at: 5,
        applied: 5,
        commit: 5,
        record: Some(updated(&[A], &[B, C], &[A, B, C], 5)),
        ..grown()
    }
}

fn one_voter_waits_for_both_learners() -> Result<(), String> {
    expect(&one_voter_two_learners().answer(C, 4, Some(0)), Got::Wait)
}

fn one_voter_promotes_both_ready_learners_in_one_joint_change() -> Result<(), String> {
    // Two back to back would leave two voters while a third machine
    // exists: one of them killed for good inside it stops the group.
    expect(&one_voter_two_learners(), Got::Grow(B, C))
}

fn a_joint_config_proposes_nothing_until_raft_leaves_it() -> Result<(), String> {
    // C is gone with a spare D: a new placement, but not while the config
    // is joint; time does not move it, Raft's leave does.
    let mut b = W { joint: true, ..c_gone() }.build();
    same("while joint", b.step(NOW), Got::Wait)?;
    same("a tick", b.tick(NOW + 1), Got::Wait)?;
    b.joint = false;
    b.config(11, &[A, B, C], &[]);
    same("once left", b.step(NOW + 2), Got::Place(vec![A, B, D]))
}

fn two_voters_promote_the_second() -> Result<(), String> {
    let w = W { voters: vec![A, B], learners: vec![C], config_at: 6, applied: 6, commit: 6, ..grown() };
    expect(&w, Got::Promote(C))
}

fn a_two_machine_resource_promotes_its_one_learner() -> Result<(), String> {
    // The founding model's survivor: with `< 2` for `<= 2`, a resource of
    // two machines never leaves one voter.
    let w = W {
        voters: vec![A],
        learners: vec![B],
        placement: vec![A, B],
        config_at: 4,
        applied: 4,
        commit: 4,
        record: Some(updated(&[A], &[B], &[A, B], 4)),
        ..founding()
    };
    expect(&w, Got::Promote(B))
}

fn a_third_machine_known_keeps_one_voter() -> Result<(), String> {
    // C is live and counted, but full, so no pick takes it: the group
    // waits at one voter for it, and promotes nobody alone.
    let w = W {
        voters: vec![A],
        learners: vec![B],
        placement: vec![A, B],
        config_at: 4,
        applied: 4,
        commit: 4,
        record: Some(updated(&[A], &[B], &[A, B], 4)),
        ..founding()
    };
    expect(&w.says(C, FULL), Got::Rest)
}

/// HEAL 2.5, "Counting machines": `hosts` names `A`, `B` and `C` as `io`
/// gives them to a dir that heard none, founding names no allowed hash,
/// and `C` never starts, so it has no row. It counts while it is not gone:
/// the group rests at one voter and a learner, and promotes `B` alone only
/// once the table tells it gone, `evict.after` past the first tick.
fn a_host_not_started_keeps_one_voter_until_it_is_gone() -> Result<(), String> {
    let w = W {
        voters: vec![A],
        learners: vec![B],
        placement: vec![A, B],
        config_at: 4,
        applied: 4,
        commit: 4,
        record: Some(updated(&[A], &[B], &[A, B], 4)),
        ..founding()
    };
    let mut b = w.build();
    let named = |l: u8, peer: u64, disk| Host { name: who(l).name, address: "", peer, disk };
    let hosts = [named(A, peer(A), Some(who(A).disk)), named(B, 0, None), named(C, 0, None)];
    let opts = members::Opts { me: who(A), address: "me:7000", hosts: &hosts, evict_ms: EVICT, dial_ms: AGAIN };
    let (mut t, mut mfx) = (Machines::new(&opts), members::Fx::new());
    t.tick(T0, &mut mfx);
    t.up(1, who(B), T0 + 1_000, &mut mfx).map_err(|e| format!("B's HELLO refused: {e:?}"))?;
    b.machines = t;
    let options = [wire::value::OBJECT, 0];
    let mut body = Vec::new();
    put_settings(&mut body, &Settings { version: 1, options: &options, hashes: &[], gate: Gate::Open });
    b.home = Home::new();
    b.home.apply(1, &record(&body)).map_err(|e| format!("the settings: {e:?}"))?;
    for (at, kind, v, l, p, of) in [
        (1, GroupKind::Founding, &[A][..], &[][..], &[A][..], 0),
        (2, GroupKind::FirstPlacement, &[], &[], &[A, B], 0),
        (3, GroupKind::Update, &[A], &[B], &[A, B], 4),
    ] {
        b.home.apply(at, &group(0, kind, v, l, p, of)).map_err(|e| format!("a group record: {e:?}"))?;
    }
    let now = T0 + 5_000;
    b.heal = Heal::new(OPTS);
    b.heal.lead(4);
    b.heal.answer(peer(B), 4, false, now);
    same("C not started", b.step(now), Got::Rest)?;
    b.machines_tick(T0 + EVICT + 1);
    let now = T0 + EVICT + 2;
    b.heal.answer(peer(B), 4, false, now);
    same("C gone", b.step(now), Got::Promote(B))
}

/// Two voters, `A` and `B`, placed with `C`, which is not in the config.
fn two_placed_on_three() -> W {
    W {
        voters: vec![A, B],
        placement: vec![A, B, C],
        config_at: 6,
        applied: 6,
        commit: 6,
        record: Some(updated(&[A, B], &[], &[A, B, C], 6)),
        ..founding()
    }
}

fn two_voters_step_back_while_a_gone_machine_is_listed() -> Result<(), String> {
    // Both voters answer; C is gone to the leader but a directory still
    // lists it: three machines, two live, so B is made a learner again,
    // as the founding model's step back does.
    expect(&two_placed_on_three().st(C, St::GoneListed), Got::Demote(B))
}

fn two_voters_rest_once_the_gone_machine_is_no_longer_listed() -> Result<(), String> {
    // No listing has named C within `evict.after`: the resource has two
    // machines, and two voters rest.
    expect(&two_placed_on_three().st(C, St::Gone), Got::Rest)
}

fn a_gone_voter_is_never_made_a_learner() -> Result<(), String> {
    // B is gone and has not answered: a step back could not commit at two
    // voters and would make B a learner once it was back and live. C, live
    // and placed, is added instead.
    expect(&two_placed_on_three().st(B, St::Gone).answer(B, 6, None), Got::Learner(C))
}

fn one_voter_waits_while_a_listing_counts_a_gone_machine() -> Result<(), String> {
    // B is a ready learner; C, gone, with no address to dial, is still
    // listed: three machines, so B is not promoted alone, and the step
    // waits, since time alone takes C out of the count.
    let w = W {
        voters: vec![A],
        learners: vec![B],
        placement: vec![A, B],
        config_at: 4,
        applied: 4,
        commit: 4,
        record: Some(updated(&[A], &[B], &[A, B], 4)),
        ..founding()
    }
    .with(C, M { st: St::GoneListed, address: false, ..UP });
    let mut b = w.build();
    same("while it is listed", b.step(NOW), Got::Wait)?;
    same("a tick", b.tick(NOW + 1), Got::Wait)?;
    let later = NOW + EVICT;
    b.heal.answer(peer(B), b.commit, false, later);
    same("once its listing is older than evict.after", b.step(later), Got::Promote(B))
}

/// One voter, `A`, placed on `A`, `B` and `C`, `B` a learner caught up
/// and `C` outside the config.
fn one_ready_of_two_placed() -> W {
    W {
        voters: vec![A],
        learners: vec![B],
        placement: vec![A, B, C],
        config_at: 4,
        placed_at: 3,
        applied: 4,
        commit: 4,
        record: Some(updated(&[A], &[B], &[A, B, C], 4)),
        ..founding()
    }
}

fn one_voter_promotes_alone_once_a_placed_machine_is_gone_for_good() -> Result<(), String> {
    // C is gone, no listing names it, and no spare can take its place:
    // the resource has two machines, so B goes alone.
    let mut b = one_ready_of_two_placed().st(C, St::Gone).build();
    same("the step", b.step(NOW), Got::Promote(B))?;
    b.heal.proposed(5);
    b.config(5, &[A, B], &[]);
    b.heal.answer(peer(B), 5, false, NOW + 1);
    same("then two voters", b.step(NOW + 1), Got::Update(5))?;
    b.home.apply(3, &group(0, GroupKind::Update, &[A, B], &[], &[A, B, C], 5)).unwrap();
    same("and they rest", b.step(NOW + 2), Got::Rest)
}

fn a_gone_placed_machine_still_listed_keeps_one_voter() -> Result<(), String> {
    // C is gone but still listed: three machines, so B does not go alone,
    // nor back to back with C; once the listing is older than
    // `evict.after`, it goes alone.
    let mut b = one_ready_of_two_placed().st(C, St::GoneListed).build();
    same("while C is listed", b.step(NOW), Got::Wait)?;
    let later = NOW + EVICT;
    b.heal.answer(peer(B), b.commit, false, later);
    same("once its listing is old", b.step(later), Got::Promote(B))
}

fn a_promotion_held_back_waits_on_no_answer() -> Result<(), String> {
    // B is behind, but C, live and full, is counted and cannot be picked,
    // so B could not go even caught up: the step rests, and does not run
    // in full at each tick.
    let w = W {
        voters: vec![A],
        learners: vec![B],
        placement: vec![A, B],
        config_at: 4,
        applied: 4,
        commit: 4,
        record: Some(updated(&[A], &[B], &[A, B], 4)),
        ..founding()
    };
    let mut b = w.says(C, FULL).answer(B, 3, Some(0)).build();
    same("the step", b.step(NOW), Got::Rest)?;
    same("a tick", b.tick(NOW + 1), Got::Rest)
}

fn a_two_machine_resource_rests_at_two_voters() -> Result<(), String> {
    let w = W {
        voters: vec![A, B],
        placement: vec![A, B],
        config_at: 6,
        applied: 6,
        commit: 6,
        record: Some(updated(&[A, B], &[], &[A, B], 6)),
        ..founding()
    };
    expect(&w, Got::Rest)
}

fn a_gone_learner_is_dropped() -> Result<(), String> {
    let w = W {
        voters: vec![A],
        learners: vec![B],
        placement: vec![A, B],
        config_at: 4,
        applied: 4,
        commit: 4,
        record: Some(updated(&[A], &[B], &[A, B], 4)),
        ..founding()
    };
    expect(&w.st(B, St::Gone), Got::Remove(B))
}

fn two_voters_grow_again_when_a_machine_comes() -> Result<(), String> {
    let w = W {
        voters: vec![A, B],
        placement: vec![A, B],
        config_at: 6,
        applied: 6,
        commit: 6,
        record: Some(updated(&[A, B], &[], &[A, B], 6)),
        ..founding()
    };
    expect(&w.with(C, UP), Got::Place(vec![A, B, C]))
}

fn growth_walks_from_one_voter_to_three() -> Result<(), String> {
    // Each change applied as Node will apply it, the home table taking
    // each record ask as the home group would.
    use wire::system::GroupKind::{FirstPlacement, Update};
    let mut b = founding().with(B, UP).with(C, UP).build();
    same("1", b.step(NOW), Got::First(vec![A, B, C]))?;
    b.home.apply(2, &group(0, FirstPlacement, &[], &[], &[A, B, C], 0)).unwrap();
    same("2", b.step(NOW), Got::Place(vec![A, B, C]))?;
    b.heal.proposed(2);
    same("3", b.step(NOW), Got::Wait)?;
    b.place(2, &[A, B, C]);
    same("4", b.step(NOW), Got::Learner(B))?;
    b.heal.proposed(3);
    b.config(3, &[A], &[B]);
    same("5", b.step(NOW), Got::Learner(C))?;
    b.heal.proposed(4);
    b.config(4, &[A], &[B, C]);
    b.heal.answer(peer(B), 4, false, NOW);
    same("6", b.step(NOW), Got::Update(4))?;
    b.home.apply(3, &group(0, Update, &[A], &[B, C], &[A, B, C], 4)).unwrap();
    same("7", b.step(NOW), Got::Wait)?;
    b.heal.answer(peer(C), 4, false, NOW);
    same("8", b.step(NOW), Got::Grow(B, C))?;
    b.heal.proposed(5);
    b.config(5, &[A, B, C], &[]);
    b.joint = true;
    same("9", b.step(NOW), Got::Update(5))?;
    b.home.apply(4, &group(0, Update, &[A, B, C], &[], &[A, B, C], 5)).unwrap();
    same("10", b.step(NOW), Got::Wait)?;
    b.config(6, &[A, B, C], &[]);
    b.joint = false;
    same("11", b.step(NOW), Got::Rest)
}

// Healing.

/// A healthy group whose voter `C` is gone, with a spare `D`.
fn c_gone() -> W {
    healthy().st(C, St::Gone).with(D, UP)
}

fn a_gone_voters_place_goes_to_a_pick() -> Result<(), String> {
    expect(&c_gone(), Got::Place(vec![A, B, D]))
}

fn the_pick_takes_the_gone_machines_place() -> Result<(), String> {
    let w = W { placement: vec![A, C, B], record: Some(updated(&[A, B, C], &[], &[A, C, B], 10)), ..c_gone() };
    expect(&w, Got::Place(vec![A, D, B]))
}

fn a_retiring_machines_place_goes_to_a_pick() -> Result<(), String> {
    expect(&healthy().says(C, RETIRING).with(D, UP), Got::Place(vec![A, B, D]))
}

fn a_pick_among_one_copy_and_five_takes_the_one_with_one() -> Result<(), String> {
    // G8's pick table: D, the lower peer id, holds five copies; E one.
    expect(&healthy().st(C, St::Gone).load(D, 5, 0).load(E, 1, 0), Got::Place(vec![A, B, E]))
}

fn a_pick_of_equal_copies_takes_the_most_room() -> Result<(), String> {
    expect(&healthy().st(C, St::Gone).load(D, 2, 10).load(E, 2, 200), Got::Place(vec![A, B, E]))
}

fn a_pick_takes_a_listed_machine_before_one_never_listed() -> Result<(), String> {
    // D is known by its HELLO alone: its load is not known, and reads 0
    // copies. E, listed with three, is the pick.
    let w = healthy().st(C, St::Gone).with(D, M { listed: false, ..UP }).load(E, 3, 0);
    expect(&w, Got::Place(vec![A, B, E]))
}

fn a_pick_of_equal_loads_takes_the_lower_peer() -> Result<(), String> {
    expect(&healthy().st(C, St::Gone).load(E, 2, 10).load(D, 2, 10), Got::Place(vec![A, B, D]))
}

fn a_pick_passes_over_a_retiring_machine() -> Result<(), String> {
    expect(&healthy().st(C, St::Gone).says(D, RETIRING).load(E, 3, 0), Got::Place(vec![A, B, E]))
}

fn a_pick_passes_over_a_machine_with_no_allowed_hash() -> Result<(), String> {
    let w = healthy().st(C, St::Gone).with(D, M { code: false, ..UP }).load(E, 3, 0);
    expect(&w, Got::Place(vec![A, B, E]))
}

/// What a machine says of its code replaces what it said before (HEAL
/// 2.5, "How a pick ranks machines"): `D`, the quietest spare, said the
/// allowed hash in its listing, then says another in its `HELLO`, so the
/// next pick passes it over.
fn a_pick_passes_over_a_machine_that_says_another_hash_since() -> Result<(), String> {
    let w = healthy().st(C, St::Gone).with(D, UP).load(E, 3, 0);
    same("D says the allowed hash", step(&w), Got::Place(vec![A, B, D]))?;
    let mut b = w.build();
    let n = b.machines.server(peer(D)).ok_or("D has a row")?;
    b.words.said(n, &OTHER);
    same("D says another since", b.step(NOW), Got::Place(vec![A, B, E]))
}

fn a_pick_passes_over_a_machine_not_reached() -> Result<(), String> {
    expect(&healthy().st(C, St::Gone).st(D, St::Listed).load(E, 3, 0), Got::Place(vec![A, B, E]))
}

fn a_pick_passes_over_a_full_machine() -> Result<(), String> {
    expect(&healthy().st(C, St::Gone).says(D, FULL).load(E, 3, 0), Got::Place(vec![A, B, E]))
}

fn a_spare_known_only_by_the_directory_is_dialled() -> Result<(), String> {
    expect(&healthy().st(C, St::Gone).st(D, St::Listed), Got::Dial(D))
}

fn a_dial_waits_its_time() -> Result<(), String> {
    let mut b = healthy().st(C, St::Gone).st(D, St::Listed).build();
    same("the first step", b.step(NOW), Got::Dial(D))?;
    b.reach(D, NOW);
    same("a step soon after", b.step(NOW + AGAIN - 1), Got::Wait)?;
    same("a step a dial's time after", b.step(NOW + AGAIN), Got::Dial(D))?;
    b.up(D, 99, NOW + AGAIN + 5);
    same("once its link is up", b.step(NOW + AGAIN + 5), Got::Place(vec![A, B, D]))
}

fn the_least_lately_dialled_spare_is_dialled() -> Result<(), String> {
    let w = healthy()
        .st(C, St::Gone)
        .with(D, M { st: St::Listed, dialled: Some(10), ..UP })
        .with(E, M { st: St::Listed, copies: 4, ..UP });
    expect(&w, Got::Dial(E))
}

fn with_no_spare_three_voters_rest() -> Result<(), String> {
    expect(&healthy().st(C, St::Gone), Got::Rest)
}

fn a_placed_machine_with_no_allowed_hash_gives_its_place() -> Result<(), String> {
    // D, placed in C's place, cannot run the code, so no add takes it: it
    // gives its place to the spare E, as a gone machine would.
    let w = W {
        placement: vec![A, B, D],
        placed_at: 11,
        record: Some(updated(&[A, B, C], &[], &[A, B, D], 11)),
        ..healthy()
    };
    expect(&w.st(C, St::Gone).with(D, M { code: false, ..UP }).with(E, UP), Got::Place(vec![A, B, E]))
}

/// Three voters, `C` gone, the placement healed to `A`, `B` and `D`.
fn healed() -> W {
    W {
        placement: vec![A, B, D],
        placed_at: 11,
        applied: 12,
        commit: 12,
        record: Some(updated(&[A, B, C], &[], &[A, B, D], 11)),
        ..c_gone()
    }
}

fn the_placed_machine_is_added_as_a_learner() -> Result<(), String> {
    expect(&healed(), Got::Learner(D))
}

fn a_placed_machine_not_reached_is_dialled_before_its_add() -> Result<(), String> {
    expect(&healed().st(D, St::Listed), Got::Dial(D))
}

fn the_dial_before_an_add_waits_its_time() -> Result<(), String> {
    let mut b = healed().st(D, St::Listed).build();
    same("the first step", b.step(NOW), Got::Dial(D))?;
    b.reach(D, NOW);
    same("a step soon after", b.step(NOW + 1), Got::Wait)?;
    same("a step a dial's time after", b.step(NOW + AGAIN), Got::Dial(D))
}

/// [`healed`], `D` added as a learner.
fn learning() -> W {
    W {
        learners: vec![D],
        config_at: 13,
        applied: 13,
        commit: 13,
        record: Some(updated(&[A, B, C], &[D], &[A, B, D], 13)),
        ..healed()
    }
}

fn a_learner_behind_the_commit_waits() -> Result<(), String> {
    expect(&learning().answer(D, 12, Some(0)), Got::Wait)
}

/// HEAL 2.4, "Answering now": a learner caught up whose last answer is
/// two heartbeat intervals old answers now and is promoted; one a
/// millisecond older waits.
fn a_learner_answers_now_for_two_heartbeat_intervals() -> Result<(), String> {
    same("at two intervals", step(&learning().answer(D, 13, Some(ANSWER))), Got::Promote(D))?;
    same("a millisecond past", step(&learning().answer(D, 13, Some(ANSWER + 1))), Got::Wait)
}

fn a_full_learner_does_not_answer_now() -> Result<(), String> {
    expect(&learning().says(D, FULL), Got::Wait)
}

/// The door a refused `APPENDED` takes; its hint, the follower's own log
/// end, does not reach the step.
fn refusal(b: &mut Built, l: u8, _hint: u64, now: u64) {
    b.heal.refused(peer(l), false, now);
}

fn a_refused_append_raises_no_match() -> Result<(), String> {
    // D holds 12 of 13 and then refuses an append, its hint 20 (its log's
    // end, entries of another term): it answers now, but holds no more.
    let mut b = learning().answer(D, 12, Some(1_000)).build();
    refusal(&mut b, D, 20, NOW);
    same("after the refusal", b.step(NOW), Got::Wait)?;
    b.heal.answer(peer(D), 13, false, NOW + 1);
    same("once it takes the append", b.step(NOW + 1), Got::Promote(D))
}

fn a_retiring_learners_place_goes_to_a_pick() -> Result<(), String> {
    expect(&learning().says(D, RETIRING).with(E, UP), Got::Place(vec![A, B, E]))
}

fn a_retiring_learner_is_not_promoted() -> Result<(), String> {
    // D retiring, and no spare to take its place: C is gone, with no
    // address to dial it at.
    expect(&learning().says(D, RETIRING).with(C, M { st: St::Gone, address: false, ..UP }), Got::Rest)
}

fn a_ready_learner_goes_from_three_voters_to_four() -> Result<(), String> {
    expect(&learning(), Got::Promote(D))
}

fn four_voters_remove_the_gone_one() -> Result<(), String> {
    let w = W { voters: vec![A, B, C, D], learners: vec![], config_at: 14, applied: 14, commit: 14, ..learning() };
    expect(&w, Got::Remove(C))
}

/// Four live voters, the placement leaving `D` out.
fn four() -> W {
    W {
        voters: vec![A, B, C, D],
        config_at: 14,
        applied: 14,
        commit: 14,
        record: Some(updated(&[A, B, C, D], &[], &[A, B, C], 14)),
        ..healthy()
    }
}

fn four_voters_remove_the_one_the_placement_leaves_out() -> Result<(), String> {
    expect(&four(), Got::Remove(D))
}

fn a_surplus_removal_waits_for_the_others() -> Result<(), String> {
    expect(&four().answer(C, 14, Some(ANSWER + 1)), Got::Wait)?;
    expect(&four().answer(C, 13, Some(0)), Got::Wait)
}

fn three_voters_keep_a_voter_the_placement_leaves_out() -> Result<(), String> {
    // C live but left out by the placement: no surplus removal from three.
    let w = W { placement: vec![A, B, D], placed_at: 11, ..learning() }.st(C, St::Up(0)).answer(D, 12, Some(0));
    expect(&w, Got::Wait)
}

fn four_voters_promote_no_learner() -> Result<(), String> {
    // C and D both left out and each waiting on the other; E is placed and
    // ready, but a fifth voter is never made.
    let w = W {
        voters: vec![A, B, C, D],
        learners: vec![E],
        placement: vec![A, B, E],
        config_at: 15,
        applied: 15,
        commit: 15,
        record: Some(updated(&[A, B, C, D], &[E], &[A, B, E], 15)),
        ..healthy()
    };
    expect(&w.answer(C, 15, Some(ANSWER + 1)).answer(D, 15, Some(ANSWER + 1)), Got::Wait)
}

fn a_gone_voter_goes_before_a_gone_learner() -> Result<(), String> {
    let w = W {
        voters: vec![A, C, D, E],
        learners: vec![B],
        placement: vec![A, C, D],
        config_at: 15,
        applied: 15,
        commit: 15,
        record: Some(updated(&[A, C, D, E], &[B], &[A, C, D], 15)),
        ..healthy()
    };
    expect(&w.st(B, St::Gone).st(E, St::Gone), Got::Remove(E))
}

fn the_leader_is_never_removed() -> Result<(), String> {
    // C leads and the placement leaves it out: it hands over first.
    let w = W { me: C, placement: vec![A, B, D], record: Some(updated(&[A, B, C, D], &[], &[A, B, D], 14)), ..four() };
    expect(&w, Got::Rest)
}

fn the_leader_is_never_made_a_learner() -> Result<(), String> {
    // B leads; C is gone and still listed: A is made a learner, never B.
    expect(&W { me: B, ..two_placed_on_three() }.st(C, St::GoneListed), Got::Demote(A))
}

fn two_groups_keep_no_standby() -> Result<(), String> {
    let w = W { groups: 2, learners: vec![D], record: Some(updated(&[A, B, C], &[D], &[A, B, C], 10)), ..healthy() };
    expect(&w, Got::Remove(D))
}

/// HEAL 2.5 item 6: a resource of one group keeps no standby either, so
/// a learner the placement leaves out goes.
fn one_group_keeps_no_standby() -> Result<(), String> {
    let w = W { learners: vec![D], record: Some(updated(&[A, B, C], &[D], &[A, B, C], 10)), ..healthy() };
    expect(&w, Got::Remove(D))
}

fn a_healthy_group_rests() -> Result<(), String> {
    expect(&healthy().with(D, UP).with(E, M { st: St::Listed, ..UP }), Got::Rest)
}

fn a_tick_at_rest_gives_nothing() -> Result<(), String> {
    let mut b = healthy().with(D, UP).build();
    same("the step", b.step(NOW), Got::Rest)?;
    same("a tick", b.tick(NOW + 1), Got::Rest)?;
    same("a tick much later", b.tick(NOW + EVICT), Got::Rest)
}

fn nothing_goes_into_the_log_while_a_change_is_in_flight() -> Result<(), String> {
    expect(&W { busy: Some(13), ..c_gone() }, Got::Wait)?;
    expect(&W { busy: Some(12), ..c_gone() }, Got::Place(vec![A, B, D]))
}

fn a_gain_counts_the_log_as_in_flight() -> Result<(), String> {
    let mut b = c_gone().build();
    b.heal.lead(20);
    same("before the log is applied", b.step(NOW), Got::Wait)?;
    b.applied = 20;
    same("once it is", b.step(NOW), Got::Place(vec![A, B, D]))
}

fn a_dropped_change_is_asked_again() -> Result<(), String> {
    let mut b = c_gone().build();
    same("the step", b.step(NOW), Got::Place(vec![A, B, D]))?;
    same("before its index is told", b.step(NOW), Got::Wait)?;
    b.heal.dropped();
    same("once it is dropped", b.step(NOW), Got::Place(vec![A, B, D]))
}

fn a_step_after_a_change_waits_for_its_index() -> Result<(), String> {
    let mut b = c_gone().build();
    same("the step", b.step(NOW), Got::Place(vec![A, B, D]))?;
    b.heal.proposed(13);
    same("a tick before its apply", b.tick(NOW + 1), Got::Wait)?;
    b.place(13, &[A, B, D]);
    same("once applied", b.step(NOW + 2), Got::Learner(D))
}

/// A group of two voters that steps back: the world a step back is given
/// on.
fn stepping_back() -> W {
    two_placed_on_three().st(C, St::GoneListed)
}

/// Each kind of change for the group's log is in flight until Node tells
/// its index or its drop: a step and a tick right after it wait.
fn each_change_for_the_log_is_in_flight_until_told() -> Result<(), String> {
    let four = W {
        voters: vec![A, B, C, D],
        learners: vec![],
        config_at: 14,
        applied: 14,
        commit: 14,
        record: Some(updated(&[A, B, C, D], &[], &[A, B, D], 14)),
        ..learning()
    };
    let kinds = [
        ("a placement", c_gone(), Got::Place(vec![A, B, D])),
        ("an add", healed(), Got::Learner(D)),
        ("a promotion", learning(), Got::Promote(D)),
        ("a step back", stepping_back(), Got::Demote(B)),
        ("a removal", four, Got::Remove(C)),
    ];
    for (what, w, want) in kinds {
        let mut b = w.build();
        same(what, b.step(NOW), want)?;
        same(&format!("a step after {what}"), b.step(NOW), Got::Wait)?;
        same(&format!("a tick after {what}"), b.tick(NOW + 1), Got::Wait)?;
    }
    Ok(())
}

/// A gain forgets the answers of the term before: a learner caught up then
/// is not promoted until it answers in this term.
fn a_second_gain_forgets_the_answers() -> Result<(), String> {
    let mut b = learning().build();
    same("the step", b.step(NOW), Got::Promote(D))?;
    b.heal.lead(b.applied);
    same("after a second gain", b.step(NOW), Got::Wait)?;
    b.heal.answer(peer(D), b.commit, false, NOW);
    same("once it answers again", b.step(NOW), Got::Promote(D))
}

// Hints.

fn a_gone_hint_heals_at_once() -> Result<(), String> {
    let w = W { gone_hints: vec![C], ..healthy() }.st(C, St::Down(10)).with(D, UP);
    expect(&w, Got::Place(vec![A, B, D]))
}

fn a_gone_hint_for_a_machine_linked_is_passed_over() -> Result<(), String> {
    expect(&W { gone_hints: vec![C], ..healthy() }.with(D, UP), Got::Rest)
}

fn a_gone_hint_stays_stale_after_its_link_came() -> Result<(), String> {
    // The hint came while C's link was up; the link then went down: the
    // stale hint is not taken.
    let mut b = W { gone_hints: vec![C], ..healthy() }.with(D, UP).build();
    same("the step", b.step(NOW), Got::Rest)?;
    let n = b.machines.server(peer(C)).unwrap();
    let link = b.machines.get(n).unwrap().link.unwrap();
    b.machines.down(n, link);
    same("after the link went down", b.step(NOW + 1), Got::Rest)
}

fn a_place_hint_is_written() -> Result<(), String> {
    expect(&W { place_hint: Some(vec![A, B, D]), ..healthy() }.with(D, UP), Got::Place(vec![A, B, D]))
}

fn a_place_hint_is_dropped_once_stored() -> Result<(), String> {
    let mut b = W { place_hint: Some(vec![A, B, D]), ..healthy() }.with(D, UP).build();
    same("the step", b.step(NOW), Got::Place(vec![A, B, D]))?;
    b.heal.proposed(13);
    b.place(13, &[A, B, D]);
    same("once stored", b.step(NOW), Got::Learner(D))?;
    b.heal.dropped();
    b.place(14, &[A, B, C]);
    same("after a later placement, not written again", b.step(NOW), Got::Rest)
}

fn a_place_hint_naming_a_machine_twice_is_dropped() -> Result<(), String> {
    expect(&W { place_hint: Some(vec![A, D, D]), ..healthy() }.with(D, UP), Got::Rest)
}

fn a_place_hint_waits_while_a_change_is_in_flight() -> Result<(), String> {
    expect(&W { place_hint: Some(vec![A, B, D]), busy: Some(13), ..healthy() }.with(D, UP), Got::Wait)
}

// The group's record.

fn a_record_behind_the_config_is_written_again() -> Result<(), String> {
    expect(&W { record: Some(updated(&[A, B], &[C], &[A, B, C], 8)), ..healthy() }, Got::Update(10))
}

fn a_record_behind_the_placement_is_written_again() -> Result<(), String> {
    let w = W { placed_at: 11, record: Some(updated(&[A, B, C], &[], &[A, C, B], 10)), ..healthy() };
    expect(&w, Got::Update(11))
}

fn a_record_ahead_of_the_applied_config_waits() -> Result<(), String> {
    expect(&W { record: Some(updated(&[A, B, C, D], &[], &[A, B, C], 15)), ..healthy() }, Got::Rest)
}

fn a_record_ask_is_sent_again_only_after_a_while() -> Result<(), String> {
    let mut b = W { record: Some(updated(&[A, B], &[C], &[A, B, C], 8)), ..healthy() }.build();
    same("the step", b.step(NOW), Got::Update(10))?;
    same("a step soon after", b.step(NOW + AGAIN - 1), Got::Wait)?;
    same("a step a dial's time after", b.step(NOW + AGAIN), Got::Update(10))?;
    b.config(16, &[A, B, C], &[]);
    same("a later config, at once", b.step(NOW + AGAIN + 1), Got::Update(16))
}

fn the_record_is_written_while_a_change_is_in_flight() -> Result<(), String> {
    let w = W { busy: Some(13), record: Some(updated(&[A, B], &[C], &[A, B, C], 8)), ..healthy() };
    expect(&w, Got::Update(10))
}

// The page's model.

/// Three seeds of 2,000 drawn worlds: the step gives what the page's
/// model gives on each.
fn the_step_follows_the_pages_model() -> Result<(), String> {
    for seed in [1u64, 2, 3] {
        let mut d = Draw(seed);
        for k in 0..2_000 {
            let w = d.world();
            let want = model(&w);
            let got = step(&w);
            if got != want {
                return Err(format!("seed {seed}, world {k}: got {got:?}, the model {want:?}: {w:?}"));
            }
        }
    }
    Ok(())
}

/// `hosts` names `A`, then `B`, which leads: the first row of the table is
/// `A`'s. `A` gone gives its place to `D`, and `B` stays at four voters.
fn a_server_hosts_does_not_name_first_heals() -> Result<(), String> {
    let w = W { me: B, hosts: true, ..healthy() }.st(A, St::Gone).with(D, UP);
    expect(&w, Got::Place(vec![D, B, C]))?;
    let w = W { me: B, hosts: true, placement: vec![A, C, D], ..four() };
    expect(&w, Got::Rest)
}

/// The model again, on tables whose rows `hosts` numbers.
fn the_step_follows_the_pages_model_on_a_table_of_hosts() -> Result<(), String> {
    let mut d = Draw(6);
    for k in 0..2_000 {
        let w = W { hosts: true, ..d.back_world() };
        same(&format!("world {k}: {w:?}"), step(&w), model(&w))?;
    }
    Ok(())
}

/// The page's safety properties hold on drawn worlds and on drawn runs of
/// inputs after each, read apart from the model (`heals/props.rs`).
fn the_pages_safety_properties_hold_on_drawn_runs() -> Result<(), String> {
    props::hold(&[11, 12, 13], 1_000, 40, 10, false)
}

/// A step at rest gives nothing later too, with no new fact: time alone
/// moves nothing it reads to a change. Each drawn world at rest is ticked,
/// and stepped in full, at later times.
fn a_step_at_rest_stays_at_rest_as_time_passes() -> Result<(), String> {
    let mut rested = 0;
    for seed in [4u64, 5] {
        let mut d = Draw(seed);
        for k in 0..2_000 {
            let w = d.world();
            let mut b = w.build();
            if b.step(NOW) != Got::Rest {
                continue;
            }
            rested += 1;
            for later in [1, ANSWER + 1, AGAIN, EVICT / 2, EVICT] {
                let tick = b.tick(NOW + later);
                let mut again = w.build();
                let full = again.step(NOW + later);
                if tick != Got::Rest || !matches!(full, Got::Rest | Got::Wait) {
                    return Err(format!(
                        "seed {seed}, world {k}: at rest, then a tick {tick:?} and a step {full:?} {later} ms later: {w:?}"
                    ));
                }
            }
        }
    }
    hold(rested > 300, &format!("only {rested} drawn worlds at rest"))
}
