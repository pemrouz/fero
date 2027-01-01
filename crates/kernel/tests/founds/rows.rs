//! The rows: each a name and a check (spec/HEAL.md 2.3, "As built in the
//! kernel"). `tests/found.rs` runs them all with every rule on;
//! `tests/found.rs` runs them with one rule off at a time.

use kernel::found::{
    born, check, first_voter, makes, one_box, runs, votes, Bad, Dir, Frame, Held, In, Out, Seed, Step,
};
use kernel::home::Home;
use wire::answer::Run as SlotRun;
use wire::raft_heal::{put_peers, Head, Message, Snapshot, SnapshotHead, Verb};
use wire::system::GroupKind;
use wire::tape::Group;
use wire::Reader;

use super::world::{none, runs as drawn, standard};
use super::{
    bad, first_entry, founding, founding_by, group_record, hold, home_of, id, none_held, opening, outcome_record,
    own_of, page_first, page_first_entry, page_opening, read_back, row_of, same, whole, Read, Rows, Run, Table, A, B,
    C, D, FIRST, T0,
};

/// Every row.
pub const ROWS: Table = &[
    // The opener on one box.
    ("a_dir_with_nothing_writes_a_candidate_first", a_dir_with_nothing_writes_a_candidate_first),
    ("the_store_is_asked_only_once_the_candidate_is_written", the_store_is_asked_only_once_the_candidate_is_written),
    ("the_take_s_candidate_written_is_the_one_asked", the_take_s_candidate_written_is_the_one_asked),
    ("a_kept_answer_to_a_write_or_a_create_opens_at_once", a_kept_answer_to_a_write_or_a_create_opens_at_once),
    ("a_candidate_in_the_dir_goes_to_the_store_at_once", a_candidate_in_the_dir_goes_to_the_store_at_once),
    ("its_own_candidate_stored_founds", its_own_candidate_stored_founds),
    ("another_id_stored_is_kept_and_never_founded", another_id_stored_is_kept_and_never_founded),
    ("the_id_is_kept_only_once_the_first_entry_is_flushed", the_id_is_kept_only_once_the_first_entry_is_flushed),
    ("a_dir_that_holds_the_id_opens_at_once", a_dir_that_holds_the_id_opens_at_once),
    ("a_dir_that_holds_the_id_never_founds_whatever_comes", a_dir_that_holds_the_id_never_founds_whatever_comes),
    ("a_candidate_founded_in_an_earlier_life_is_kept", a_candidate_founded_in_an_earlier_life_is_kept),
    ("a_home_copy_with_no_first_entry_founds_on_it", a_home_copy_with_no_first_entry_founds_on_it),
    ("the_leaders_empty_entry_is_no_first_entry", the_leaders_empty_entry_is_no_first_entry),
    ("an_answer_of_another_candidate_or_step_changes_nothing", an_answer_of_another_candidate_or_step_changes_nothing),
    ("an_ask_with_no_answer_is_asked_again_the_same", an_ask_with_no_answer_is_asked_again_the_same),
    ("a_found_is_never_asked_again", a_found_is_never_asked_again),
    ("a_late_or_doubled_answer_founds_once", a_late_or_doubled_answer_founds_once),
    ("a_zero_candidate_gets_its_last_byte_1", a_zero_candidate_gets_its_last_byte_1),
    ("health_shows_the_step_and_when_it_began", health_shows_the_step_and_when_it_began),
    ("a_failed_check_refuses_the_open_and_asks_nothing", a_failed_check_refuses_the_open_and_asks_nothing),
    ("the_check_is_read_only_by_an_opener_that_may_found", the_check_is_read_only_by_an_opener_that_may_found),
    // The opener across boxes.
    ("across_boxes_it_never_writes_asks_the_store_or_founds", across_boxes_it_never_writes_asks_the_store_or_founds),
    ("a_listing_with_an_address_asks_a_check", a_listing_with_an_address_asks_a_check),
    ("a_check_keeps_the_id_it_names", a_check_keeps_the_id_it_names),
    ("the_directories_are_asked_again_after_a_growing_delay", the_directories_are_asked_again_after_a_growing_delay),
    ("it_never_gives_up_looking", it_never_gives_up_looking),
    ("a_failed_check_looks_again", a_failed_check_looks_again),
    ("a_check_with_no_answer_is_asked_again", a_check_with_no_answer_is_asked_again),
    ("an_earlier_lifes_candidate_is_never_sent_across_boxes", an_earlier_lifes_candidate_is_never_sent_across_boxes),
    // The one-box check.
    ("loopback_and_own_addresses_are_one_box", loopback_and_own_addresses_are_one_box),
    ("settings_with_no_address_are_one_box", settings_with_no_address_are_one_box),
    ("any_other_host_is_another_box", any_other_host_is_another_box),
    ("own_hosts_match_whole_and_without_case", own_hosts_match_whole_and_without_case),
    // The first entry.
    ("the_first_entry_holds_the_records_in_the_pages_order", the_first_entry_holds_the_records_in_the_pages_order),
    (
        "every_group_gets_a_founding_record_the_home_group_first",
        every_group_gets_a_founding_record_the_home_group_first,
    ),
    ("the_slot_table_splits_the_slots_evenly", the_slot_table_splits_the_slots_evenly),
    (
        "the_first_entry_holds_the_home_shares_rows_and_no_other",
        the_first_entry_holds_the_home_shares_rows_and_no_other,
    ),
    ("one_group_holds_every_seed_row_in_its_first_entry", one_group_holds_every_seed_row_in_its_first_entry),
    ("the_home_table_takes_the_first_entry_whole", the_home_table_takes_the_first_entry_whole),
    ("a_size_hint_of_no_group_or_past_4096_is_refused", a_size_hint_of_no_group_or_past_4096_is_refused),
    ("a_seed_record_that_is_no_data_change_is_refused", a_seed_record_that_is_no_data_change_is_refused),
    ("a_first_entry_past_a_batch_is_refused_and_nothing_kept", a_first_entry_past_a_batch_is_refused_and_nothing_kept),
    ("an_entry_goes_after_what_the_buffer_holds", an_entry_goes_after_what_the_buffer_holds),
    ("an_entry_of_exactly_a_batchs_room_is_made", an_entry_of_exactly_a_batchs_room_is_made),
    // The founding check.
    ("the_check_refuses_any_groups_share_past_a_batch", the_check_refuses_any_groups_share_past_a_batch),
    ("the_check_and_the_entries_agree", the_check_and_the_entries_agree),
    ("no_name_is_stored_that_cannot_be_founded", no_name_is_stored_that_cannot_be_founded),
    // The first voter, and who makes each group.
    ("the_first_voter_is_the_listed_machine_of_fewest_groups", the_first_voter_is_the_listed_machine_of_fewest_groups),
    ("first_voters_spread_as_groups_are_made", first_voters_spread_as_groups_are_made),
    ("every_group_s_first_voter_at_founding_is_the_founder", every_group_s_first_voter_at_founding_is_the_founder),
    ("only_the_machine_a_record_names_makes_the_group", only_the_machine_a_record_names_makes_the_group),
    ("a_group_placed_or_updated_is_made_no_more", a_group_placed_or_updated_is_made_no_more),
    ("a_record_naming_another_voter_makes_nothing_here", a_record_naming_another_voter_makes_nothing_here),
    ("a_founding_record_in_a_later_entry_makes_nothing", a_founding_record_in_a_later_entry_makes_nothing),
    ("a_copy_with_no_opening_is_made_again", a_copy_with_no_opening_is_made_again),
    // Each group's opening.
    ("an_opening_holds_its_placement_then_its_shares_rows", an_opening_holds_its_placement_then_its_shares_rows),
    ("every_seed_row_lands_once_in_the_group_of_its_slot", every_seed_row_lands_once_in_the_group_of_its_slot),
    ("an_opening_of_the_home_group_or_no_group_is_refused", an_opening_of_the_home_group_or_no_group_is_refused),
    ("an_opening_names_the_placement_its_record_names", an_opening_names_the_placement_its_record_names),
    ("an_opening_past_a_batch_is_refused_and_nothing_kept", an_opening_past_a_batch_is_refused_and_nothing_kept),
    ("an_opening_reads_a_table_in_another_order_whole", an_opening_reads_a_table_in_another_order_whole),
    // The founding models' findings.
    ("the_model_each_group_opens_only_its_own_share", the_model_each_group_opens_only_its_own_share),
    ("the_model_the_first_entry_applies_no_other_groups_row", the_model_the_first_entry_applies_no_other_groups_row),
    ("the_model_only_the_named_machine_makes_a_group_once", the_model_only_the_named_machine_makes_a_group_once),
    ("the_model_no_group_is_made_before_the_home_group", the_model_no_group_is_made_before_the_home_group),
    // The born copy.
    ("any_leaders_append_or_a_first_chunk_makes_a_copy", any_leaders_append_or_a_first_chunk_makes_a_copy),
    ("no_other_frame_makes_a_copy", no_other_frame_makes_a_copy),
    ("a_lost_first_append_leaves_no_learner_unborn", a_lost_first_append_leaves_no_learner_unborn),
    ("term_0_no_link_or_no_room_makes_no_copy", term_0_no_link_or_no_room_makes_no_copy),
    ("a_frame_below_the_known_incarnation_makes_no_copy", a_frame_below_the_known_incarnation_makes_no_copy),
    ("a_snapshot_message_is_read_as_its_frame", a_snapshot_message_is_read_as_its_frame),
    ("a_born_copy_votes_only_once_a_config_names_it", a_born_copy_votes_only_once_a_config_names_it),
    // Drawn runs.
    ("drawn_runs_found_one_id_a_name", drawn_runs_found_one_id_a_name),
    ("drawn_runs_end_with_every_opener_holding_the_id", drawn_runs_end_with_every_opener_holding_the_id),
    ("drawn_runs_never_found_from_a_dir_that_holds_the_id", drawn_runs_never_found_from_a_dir_that_holds_the_id),
    ("drawn_runs_never_found_across_boxes", drawn_runs_never_found_across_boxes),
    ("drawn_runs_first_entries_read_back_as_the_page_says", drawn_runs_first_entries_read_back_as_the_page_says),
    ("drawn_runs_ask_nothing_a_failed_check_refuses", drawn_runs_ask_nothing_a_failed_check_refuses),
    ("drawn_runs_reach_each_case", drawn_runs_reach_each_case),
];

// ---- The opener on one box ----

fn a_dir_with_nothing_writes_a_candidate_first() -> Result<(), String> {
    let r = Run::open(T0, Dir::Nothing, Held::Nothing, true, id(5));
    same("the first ask", r.first(), Out::Write(id(5)))?;
    same("the step", r.o.at(), Step::Writing)?;
    same("its start", r.o.since(), T0)?;
    same("the id held", r.o.id(), None)
}

fn the_store_is_asked_only_once_the_candidate_is_written() -> Result<(), String> {
    let mut r = Run::open(T0, Dir::Nothing, Held::Nothing, true, id(5));
    same("a tick before the write's answer", r.step(T0 + 10, In::Tick), Out::Nothing)?;
    same("a store's answer before the write's", r.step(T0 + 30, In::Stored(id(5))), Out::Nothing)?;
    same("still writing", r.o.at(), Step::Writing)?;
    same("its candidate written", r.step(T0 + 40, In::Written(id(5))), Out::Create(id(5)))?;
    same("the step", r.o.at(), Step::Asking)?;
    let creates = r.outs.iter().position(|o| matches!(o, Out::Create(_)));
    same("the first create comes after the write", creates, Some(r.outs.len() - 1))
}

/// spec/DISK.md 2.9: the take found a candidate in the table's `start`,
/// so the write is answered with that one, and the opener asks the store
/// with it and founds on it.
fn the_take_s_candidate_written_is_the_one_asked() -> Result<(), String> {
    let mut r = Run::open(T0, Dir::Nothing, Held::Nothing, true, id(5));
    same("the take's candidate written", r.step(T0 + 1, In::Written(id(6))), Out::Create(id(6)))?;
    same("the step", r.o.at(), Step::Asking)?;
    same("its own drawn candidate written late", r.step(T0 + 2, In::Written(id(5))), Out::Nothing)?;
    same("the take's candidate stored", r.step(T0 + 3, In::Stored(id(6))), Out::Found(id(6)))
}

/// spec/DISK.md 2.9 (`genesis-conditional-create.6` at the take): the take
/// found the id kept, or the first entry, so a write or a create is
/// answered kept, and the opener opens with that id, asking and founding
/// nothing more.
fn a_kept_answer_to_a_write_or_a_create_opens_at_once() -> Result<(), String> {
    let mut w = Run::open(T0, Dir::Nothing, Held::Nothing, true, id(5));
    same("a write answered kept", w.step(T0 + 1, In::Kept(id(8))), Out::Open(id(8)))?;
    same("the id held", w.o.id(), Some(id(8)))?;
    let mut c = Run::open(T0, Dir::Candidate(id(9)), Held::Nothing, true, id(5));
    same("a create answered kept", c.step(T0 + 1, In::Kept(id(9))), Out::Open(id(9)))?;
    same("a late store's answer", c.step(T0 + 2, In::Stored(id(9))), Out::Nothing)?;
    let after = w.outs[1..].iter().chain(&c.outs[1..]);
    let founds = after.into_iter().any(|o| matches!(o, Out::Found(_) | Out::Create(_) | Out::Keep(_)));
    hold(!founds, "a kept answer asked or founded more")?;
    same("the id held", c.o.id(), Some(id(9)))
}

fn a_candidate_in_the_dir_goes_to_the_store_at_once() -> Result<(), String> {
    let r = Run::open(T0, Dir::Candidate(id(9)), Held::Nothing, true, id(5));
    same("the first ask", r.first(), Out::Create(id(9)))?;
    same("the step", r.o.at(), Step::Asking)
}

fn its_own_candidate_stored_founds() -> Result<(), String> {
    let mut r = Run::open(T0, Dir::Candidate(id(9)), Held::Nothing, true, id(5));
    same("its own candidate stored", r.step(T0 + 5, In::Stored(id(9))), Out::Found(id(9)))?;
    same("the step", r.o.at(), Step::Founding)?;
    same("the id held", r.o.id(), None)
}

fn another_id_stored_is_kept_and_never_founded() -> Result<(), String> {
    let mut r = Run::open(T0, Dir::Nothing, Held::Nothing, true, id(5));
    r.step(T0 + 1, In::Written(id(5)));
    same("another id stored", r.step(T0 + 2, In::Stored(id(8))), Out::Keep(id(8)))?;
    same("the step", r.o.at(), Step::Keeping)?;
    same("its own candidate's keep changes nothing", r.step(T0 + 3, In::Kept(id(5))), Out::Nothing)?;
    same("the stored id kept", r.step(T0 + 4, In::Kept(id(8))), Out::Open(id(8)))?;
    same("the id held", r.o.id(), Some(id(8)))?;
    hold(!r.outs.iter().any(|o| matches!(o, Out::Found(_))), "it founded on another's id")
}

fn the_id_is_kept_only_once_the_first_entry_is_flushed() -> Result<(), String> {
    let mut r = Run::open(T0, Dir::Candidate(id(9)), Held::Nothing, true, id(5));
    r.step(T0 + 1, In::Stored(id(9)));
    for t in [T0 + 1_000, T0 + 5_000, T0 + 60_000] {
        same("a tick while the first entry is not flushed", r.step(t, In::Tick), Out::Nothing)?;
    }
    same("a keep's answer before the flush", r.step(T0 + 60_001, In::Kept(id(9))), Out::Nothing)?;
    same("still founding", r.o.at(), Step::Founding)?;
    same("the flush", r.step(T0 + 60_002, In::Founded), Out::Keep(id(9)))?;
    same("the keep's answer", r.step(T0 + 60_003, In::Kept(id(9))), Out::Open(id(9)))?;
    same("the id held", r.o.id(), Some(id(9)))
}

fn a_dir_that_holds_the_id_opens_at_once() -> Result<(), String> {
    for (one, home) in [(true, Held::Nothing), (false, Held::Nothing), (true, Held::Copy), (true, Held::First)] {
        let r = Run::open(T0, Dir::Id(id(3)), home, one, id(5));
        same("the first output", r.first(), Out::Open(id(3)))?;
        same("the step", r.o.at(), Step::Open)?;
        same("the id held", r.o.id(), Some(id(3)))?;
    }
    Ok(())
}

fn a_dir_that_holds_the_id_never_founds_whatever_comes() -> Result<(), String> {
    // As if the store had lost the name: its answers name the drawn
    // candidate, or nothing comes.
    let mut r = Run::open(T0, Dir::Id(id(3)), Held::Nothing, true, id(5));
    let inputs = [
        In::Written(id(5)),
        In::Stored(id(5)),
        In::Stored(id(3)),
        In::Founded,
        In::Kept(id(5)),
        In::Listed(2),
        In::Checked(id(5)),
        In::Failed,
    ];
    let mut t = T0;
    for input in inputs {
        t += 2_000;
        r.step(t, input);
        r.step(t, In::Tick);
    }
    hold(!r.founds(), "an opener whose dir holds the id wrote, asked the store or founded")?;
    same("the id held", r.o.id(), Some(id(3)))
}

fn a_candidate_founded_in_an_earlier_life_is_kept() -> Result<(), String> {
    for one in [true, false] {
        let mut r = Run::open(T0, Dir::Candidate(id(9)), Held::First, one, id(5));
        same("the first ask", r.first(), Out::Keep(id(9)))?;
        same("the step", r.o.at(), Step::Keeping)?;
        same("the keep's answer", r.step(T0 + 1, In::Kept(id(9))), Out::Open(id(9)))?;
        hold(!r.founds(), "a founded candidate founded again")?;
    }
    Ok(())
}

/// A crash after the home group's copy was made and its leader's empty
/// entry flushed, before the first entry's flush: the copy is no founding.
/// The candidate goes to the store again, and on its own answer the opener
/// founds, on that copy; it is kept as the id only once the first entry is
/// flushed.
fn a_home_copy_with_no_first_entry_founds_on_it() -> Result<(), String> {
    for one in [true, false] {
        let mut r = Run::open(T0, Dir::Candidate(id(9)), Held::Copy, one, id(5));
        if !one {
            // Across boxes it never founds: it looks, as with no copy.
            same("across boxes, the first ask", r.first(), Out::Lookup)?;
            continue;
        }
        same("the first ask", r.first(), Out::Create(id(9)))?;
        same("the store's answer", r.step(T0 + 1, In::Stored(id(9))), Out::Found(id(9)))?;
        same("the flush", r.step(T0 + 2, In::Founded), Out::Keep(id(9)))?;
        same("the keep's answer", r.step(T0 + 3, In::Kept(id(9))), Out::Open(id(9)))?;
    }
    Ok(())
}

/// The port run (`founds/port.rs`): a founder that crashes after leading
/// its new group, its empty entry flushed, leaves a log of a config entry
/// and an empty entry, which reads as a copy, not the first entry; one
/// that crashes after the first entry's flush, its commit not flushed,
/// reads as the first entry, and the next life's copy applies it once it
/// stands again.
fn the_leaders_empty_entry_is_no_first_entry() -> Result<(), String> {
    let cut = super::port::crash(false, &[]);
    same(
        "the log at the crash",
        cut.log.iter().map(|e| (e.0, e.1 > 0)).collect::<Vec<_>>(),
        vec![(true, true), (false, false)],
    )?;
    same("what the journal holds", cut.held, Held::Copy)?;
    same("applied in the next life", cut.applied.len(), 0)?;
    same("the opener", Run::open(T0, Dir::Candidate(id(9)), cut.held, true, id(5)).first(), Out::Create(id(9)))?;
    let batch = [1, 2, 3];
    let flushed = super::port::crash(true, &batch);
    same("what the journal holds, the first entry flushed", flushed.held, Held::First)?;
    same("applied in the next life", flushed.applied, vec![batch.to_vec()])?;
    same(
        "the opener, the first entry flushed",
        Run::open(T0, Dir::Candidate(id(9)), flushed.held, true, id(5)).first(),
        Out::Keep(id(9)),
    )?;
    same("no copy", super::port::held(None), Held::Nothing)
}

fn an_answer_of_another_candidate_or_step_changes_nothing() -> Result<(), String> {
    let mut r = Run::open(T0, Dir::Candidate(id(9)), Held::Nothing, true, id(5));
    for input in [In::Written(id(9)), In::Founded, In::Listed(3), In::Checked(id(9)), In::Failed] {
        same("an answer of another step while asking", r.step(T0 + 1, input), Out::Nothing)?;
    }
    same("still asking", r.o.at(), Step::Asking)?;
    r.step(T0 + 2, In::Stored(id(8)));
    for input in [In::Kept(id(9)), In::Stored(id(9)), In::Written(id(8)), In::Founded, In::Checked(id(9))] {
        same("an answer of another id or step while keeping", r.step(T0 + 3, input), Out::Nothing)?;
    }
    same("still keeping", r.o.at(), Step::Keeping)?;
    same("its id kept", r.step(T0 + 4, In::Kept(id(8))), Out::Open(id(8)))?;
    for input in [In::Stored(id(9)), In::Founded, In::Kept(id(8)), In::Checked(id(9))] {
        same("an answer once open", r.step(T0 + 5, input), Out::Nothing)?;
    }
    same("the id held", r.o.id(), Some(id(8)))
}

fn an_ask_with_no_answer_is_asked_again_the_same() -> Result<(), String> {
    let mut r = Run::open(T0, Dir::Nothing, Held::Nothing, true, id(5));
    same("a tick inside 1 s", r.step(T0 + 999, In::Tick), Out::Nothing)?;
    same("a tick at 1 s", r.step(T0 + 1_000, In::Tick), Out::Write(id(5)))?;
    same("a tick inside 1 s of the second", r.step(T0 + 1_999, In::Tick), Out::Nothing)?;
    same("a tick at 1 s after it", r.step(T0 + 2_000, In::Tick), Out::Write(id(5)))?;
    r.step(T0 + 2_100, In::Written(id(5)));
    same("the create at 1 s", r.step(T0 + 3_100, In::Tick), Out::Create(id(5)))?;
    r.step(T0 + 3_200, In::Stored(id(7)));
    same("the keep at 1 s", r.step(T0 + 4_200, In::Tick), Out::Keep(id(7)))?;
    same("the keep again", r.step(T0 + 5_200, In::Tick), Out::Keep(id(7)))?;
    same("its answer", r.step(T0 + 5_300, In::Kept(id(7))), Out::Open(id(7)))?;
    same("nothing once open", r.step(T0 + 9_000, In::Tick), Out::Nothing)
}

fn a_found_is_never_asked_again() -> Result<(), String> {
    let mut r = Run::open(T0, Dir::Candidate(id(9)), Held::Nothing, true, id(5));
    r.step(T0, In::Stored(id(9)));
    let mut t = T0;
    for _ in 0..100 {
        t += 700;
        r.step(t, In::Tick);
    }
    same("founds asked", r.outs.iter().filter(|o| matches!(o, Out::Found(_))).count(), 1)?;
    same("asks after the found", r.outs.iter().skip(2).filter(|o| **o != Out::Nothing).count(), 0)
}

fn a_late_or_doubled_answer_founds_once() -> Result<(), String> {
    let mut r = Run::open(T0, Dir::Nothing, Held::Nothing, true, id(5));
    // Each ask asked twice; each answer comes twice, the second late.
    r.step(T0 + 1_000, In::Tick);
    r.step(T0 + 1_001, In::Written(id(5)));
    r.step(T0 + 1_002, In::Written(id(5)));
    r.step(T0 + 2_002, In::Tick);
    r.step(T0 + 2_003, In::Stored(id(5)));
    r.step(T0 + 2_004, In::Stored(id(5)));
    r.step(T0 + 2_005, In::Founded);
    r.step(T0 + 2_006, In::Founded);
    r.step(T0 + 2_007, In::Stored(id(5)));
    r.step(T0 + 2_008, In::Kept(id(5)));
    r.step(T0 + 2_009, In::Kept(id(5)));
    let count = |f: fn(&Out) -> bool| r.outs.iter().filter(|o| f(o)).count();
    same("founds", count(|o| matches!(o, Out::Found(_))), 1)?;
    same("keeps", count(|o| matches!(o, Out::Keep(_))), 1)?;
    same("opens", count(|o| matches!(o, Out::Open(_))), 1)?;
    same("the id held", r.o.id(), Some(id(5)))
}

fn a_zero_candidate_gets_its_last_byte_1() -> Result<(), String> {
    let r = Run::open(T0, Dir::Nothing, Held::Nothing, true, [0; 16]);
    let mut want = [0; 16];
    want[15] = 1;
    same("a zero draw", r.first(), Out::Write(want))?;
    let mut drawn = [0; 16];
    drawn[0] = 1;
    same("a draw with a byte set", Run::open(T0, Dir::Nothing, Held::Nothing, true, drawn).first(), Out::Write(drawn))
}

fn health_shows_the_step_and_when_it_began() -> Result<(), String> {
    let mut r = Run::open(T0, Dir::Nothing, Held::Nothing, true, id(5));
    let mut seen = vec![(r.o.at(), r.o.since())];
    r.step(T0 + 1_500, In::Tick);
    seen.push((r.o.at(), r.o.since()));
    r.step(T0 + 1_600, In::Written(id(5)));
    seen.push((r.o.at(), r.o.since()));
    r.step(T0 + 2_700, In::Tick);
    seen.push((r.o.at(), r.o.since()));
    r.step(T0 + 2_800, In::Stored(id(5)));
    seen.push((r.o.at(), r.o.since()));
    r.step(T0 + 2_900, In::Founded);
    seen.push((r.o.at(), r.o.since()));
    r.step(T0 + 3_000, In::Kept(id(5)));
    seen.push((r.o.at(), r.o.since()));
    let want = vec![
        (Step::Writing, T0),
        (Step::Writing, T0),
        (Step::Asking, T0 + 1_600),
        (Step::Asking, T0 + 1_600),
        (Step::Founding, T0 + 2_800),
        (Step::Keeping, T0 + 2_900),
        (Step::Open, T0 + 3_000),
    ];
    same("each step and its start", seen, want)
}

/// On one box, a failed founding check refuses the open: no candidate is
/// written and the store is never asked, whatever comes after.
fn a_failed_check_refuses_the_open_and_asks_nothing() -> Result<(), String> {
    for dir in [Dir::Nothing, Dir::Candidate(id(9))] {
        let mut r = Run::checked(T0, dir, Held::Nothing, true, Err(Bad::TooLarge), id(5));
        same("the first output", r.first(), Out::Refuse(Bad::TooLarge))?;
        same("the step", (r.o.at(), r.o.since()), (Step::Refused, T0))?;
        let mut t = T0;
        for input in [In::Tick, In::Written(id(5)), In::Stored(id(9)), In::Founded, In::Kept(id(9)), In::Tick] {
            t += 2_000;
            same("an input once refused", r.step(t, input), Out::Nothing)?;
        }
        hold(!r.founds(), "a refused opener wrote, asked the store or founded")?;
        same("the id held", r.o.id(), None)?;
    }
    let r = Run::checked(T0, Dir::Nothing, Held::Nothing, true, Err(Bad::Groups), id(5));
    same("a size hint refused", r.first(), Out::Refuse(Bad::Groups))
}

/// An opener that holds the id, keeps a founded candidate or looks across
/// boxes founds nothing, so a failed check changes nothing for it.
fn the_check_is_read_only_by_an_opener_that_may_found() -> Result<(), String> {
    let bad = Err(Bad::TooLarge);
    same("the id held", Run::checked(T0, Dir::Id(id(3)), Held::Nothing, true, bad, id(5)).first(), Out::Open(id(3)))?;
    same(
        "a founded candidate",
        Run::checked(T0, Dir::Candidate(id(9)), Held::First, true, bad, id(5)).first(),
        Out::Keep(id(9)),
    )?;
    same("across boxes", Run::checked(T0, Dir::Nothing, Held::Nothing, false, bad, id(5)).first(), Out::Lookup)?;
    same(
        "one box, passed",
        Run::checked(T0, Dir::Nothing, Held::Nothing, true, Ok(()), id(5)).first(),
        Out::Write(id(5)),
    )
}

// ---- The opener across boxes ----

fn across_boxes_it_never_writes_asks_the_store_or_founds() -> Result<(), String> {
    let mut r = Run::open(T0, Dir::Nothing, Held::Nothing, false, id(5));
    same("the first ask", r.first(), Out::Lookup)?;
    same("the step", r.o.at(), Step::Looking)?;
    let mut t = T0;
    for input in [In::Written(id(5)), In::Stored(id(5)), In::Founded, In::Kept(id(5)), In::Listed(0), In::Failed] {
        t += 3_000;
        r.step(t, input);
        r.step(t, In::Tick);
    }
    hold(!r.founds(), "an opener across boxes wrote, asked the store or founded")?;
    same("the id held", r.o.id(), None)
}

fn a_listing_with_an_address_asks_a_check() -> Result<(), String> {
    let mut r = Run::open(T0, Dir::Nothing, Held::Nothing, false, id(5));
    same("a listing of nothing", r.step(T0 + 10, In::Listed(0)), Out::Nothing)?;
    same("still looking", r.o.at(), Step::Looking)?;
    same("a listing of two", r.step(T0 + 20, In::Listed(2)), Out::Check)?;
    same("the step", r.o.at(), Step::Checking)
}

fn a_check_keeps_the_id_it_names() -> Result<(), String> {
    let mut r = Run::open(T0, Dir::Nothing, Held::Nothing, false, id(5));
    r.step(T0 + 1, In::Listed(1));
    same("the check's id", r.step(T0 + 2, In::Checked(id(4))), Out::Keep(id(4)))?;
    same("its keep", r.step(T0 + 3, In::Kept(id(4))), Out::Open(id(4)))?;
    same("the id held", r.o.id(), Some(id(4)))
}

/// The times the directories are asked, ticking every 10 ms from the open
/// for `ms`, with no listing.
fn lookups(ms: u64) -> Vec<u64> {
    let mut r = Run::open(T0, Dir::Nothing, Held::Nothing, false, id(5));
    let mut at = vec![T0];
    let mut t = T0;
    while t < T0 + ms {
        t += 10;
        if r.step(t, In::Tick) == Out::Lookup {
            at.push(t);
        }
    }
    at
}

fn the_directories_are_asked_again_after_a_growing_delay() -> Result<(), String> {
    let at = lookups(22_000);
    let gaps: Vec<u64> = at.windows(2).map(|w| w[1] - w[0]).collect();
    same("the waits", gaps, vec![100, 200, 400, 800, 1_600, 3_200, 5_000, 5_000, 5_000])
}

fn it_never_gives_up_looking() -> Result<(), String> {
    let at = lookups(600_000);
    let last = *at.last().unwrap();
    hold(last + 5_000 > T0 + 600_000, &format!("the last ask at {last}, ten minutes on"))?;
    hold(at.windows(2).all(|w| w[1] - w[0] <= 5_000), "two asks more than 5 s apart")
}

fn a_failed_check_looks_again() -> Result<(), String> {
    let mut r = Run::open(T0, Dir::Nothing, Held::Nothing, false, id(5));
    r.step(T0 + 10, In::Listed(1));
    // Failed before the next ask is due: it waits for it.
    same("a fail inside the wait", r.step(T0 + 20, In::Failed), Out::Nothing)?;
    same("the step", r.o.at(), Step::Looking)?;
    same("the ask when due", r.step(T0 + 100, In::Tick), Out::Lookup)?;
    r.step(T0 + 110, In::Listed(1));
    // Failed once the next ask is due: it asks at once.
    same("a fail past the wait", r.step(T0 + 400, In::Failed), Out::Lookup)?;
    same("still looking", r.o.at(), Step::Looking)
}

fn a_check_with_no_answer_is_asked_again() -> Result<(), String> {
    let mut r = Run::open(T0, Dir::Nothing, Held::Nothing, false, id(5));
    r.step(T0 + 10, In::Listed(1));
    same("a tick inside 1 s", r.step(T0 + 1_009, In::Tick), Out::Nothing)?;
    same("a tick at 1 s", r.step(T0 + 1_010, In::Tick), Out::Check)
}

fn an_earlier_lifes_candidate_is_never_sent_across_boxes() -> Result<(), String> {
    let mut r = Run::open(T0, Dir::Candidate(id(9)), Held::Nothing, false, id(5));
    same("the first ask", r.first(), Out::Lookup)?;
    let mut t = T0;
    for input in [In::Tick, In::Listed(1), In::Tick, In::Failed, In::Tick, In::Listed(1), In::Checked(id(4))] {
        t += 1_200;
        r.step(t, input);
    }
    same("the keep's answer", r.step(t + 1, In::Kept(id(4))), Out::Open(id(4)))?;
    let sent = r.outs.iter().any(
        |o| matches!(o, Out::Write(c) | Out::Create(c) | Out::Found(c) | Out::Keep(c) | Out::Open(c) if *c == id(9)),
    );
    hold(!sent, "the earlier life's candidate went out")?;
    hold(!r.founds(), "it wrote, asked the store or founded")
}

// ---- The one-box check ----

fn loopback_and_own_addresses_are_one_box() -> Result<(), String> {
    let loopback = ["localhost:7000", "LocalHost", "127.0.0.1:1", "127.255.3.4:9", "127.0.0.1", "[::1]:7000", "::1"];
    hold(one_box(&loopback, &[]), "loopback hosts are another box")?;
    hold(one_box(&["10.0.0.2:80", "127.0.0.1:7"], &["10.0.0.2:7001"]), "an own IPv4 address is another box")?;
    hold(one_box(&["[fe80::1]:7000"], &["[fe80::1]:1"]), "an own IPv6 address is another box")?;
    hold(one_box(&["box-a:7000"], &["box-a"]), "an own name is another box")
}

fn settings_with_no_address_are_one_box() -> Result<(), String> {
    hold(one_box(&[], &[]), "no address is another box")?;
    hold(one_box(&[], &["10.0.0.2"]), "no address is another box, with own addresses")
}

fn any_other_host_is_another_box() -> Result<(), String> {
    for other in [
        "10.0.0.2:7000",
        "128.0.0.1:7",
        "127.0.0.1.5:7",
        "127.0.0:7",
        "127.0.0.256",
        "1270.0.0.1",
        "127.0.0.01x",
        "example.com:7000",
        "[::2]:7000",
        "localhost.example:7",
        "",
    ] {
        hold(!one_box(&["127.0.0.1:7001", other], &["10.0.0.3"]), &format!("{other:?} read as one box"))?;
    }
    Ok(())
}

/// A host is one of this machine's own whole, in any letter case, an IPv6
/// address the same with brackets or without; a host that only starts
/// or ends like an own one is another box.
fn own_hosts_match_whole_and_without_case() -> Result<(), String> {
    for (a, own) in [
        ("box-a:7000", "BOX-A"),
        ("BOX-A:7000", "box-a"),
        ("Box-A", "bOX-a:7001"),
        ("[FE80::1]:7000", "fe80::1"),
        ("[fe80::1]:7000", "[FE80::1]"),
        ("FE80::1", "[fe80::1]:1"),
    ] {
        hold(one_box(&[a], &[own]), &format!("{a:?} with {own:?} its own read as another box"))?;
    }
    for (a, own) in [
        ("10.0.0.30:7000", "10.0.0.3"),
        ("10.0.0.3:7000", "10.0.0.30"),
        ("110.0.0.3:7000", "10.0.0.3"),
        ("box-ab:7000", "box-a"),
        ("box-a:7000", "box-ab"),
        ("[fe80::10]:7000", "fe80::1"),
    ] {
        hold(!one_box(&[a], &[own]), &format!("{a:?} with {own:?} its own read as one box"))?;
    }
    Ok(())
}

// ---- The first entry ----

/// A seed with a row in every slot, and a second in every 7th.
fn seed() -> Rows {
    Rows::every_slot()
}

fn the_first_entry_holds_the_records_in_the_pages_order() -> Result<(), String> {
    let s = seed();
    for groups in [1, 2, 3, 16, 100] {
        let f = founding(groups);
        let (entry, count) = first_entry(&f, &s.seed())?;
        page_first_entry(&f, &s, &entry, count).map_err(|e| format!("{groups} groups: {e}"))?;
    }
    Ok(())
}

fn every_group_gets_a_founding_record_the_home_group_first() -> Result<(), String> {
    let (entry, _) = first_entry(&founding(5), &Seed::none())?;
    let groups: Vec<(u16, GroupKind, Vec<u64>)> = read_back(&entry)?
        .iter()
        .filter_map(|r| match r {
            Read::System(b) => match super::body(b) {
                wire::system::Body::Group(g) => Some((g.group, g.kind, g.voters.iter().collect())),
                _ => None,
            },
            Read::Row(..) => None,
        })
        .collect();
    let want: Vec<(u16, GroupKind, Vec<u64>)> = (0..5).map(|g| (g, GroupKind::Founding, vec![A])).collect();
    same("the group records", groups, want)
}

fn the_slot_table_splits_the_slots_evenly() -> Result<(), String> {
    let mut out = Vec::new();
    for groups in [1u16, 2, 3, 7, 1_000, 3_000, 4_095, 4_096] {
        runs(groups, &mut out);
        if groups == 1 {
            same("one group's runs", out.len(), 0)?;
            continue;
        }
        let n = u64::from(groups);
        let want: Vec<SlotRun> = (0..n)
            .map(|g| SlotRun {
                first: u16::try_from(page_first(g, n)).unwrap(),
                len: page_first(g + 1, n) - page_first(g, n),
                group: u16::try_from(g).unwrap(),
            })
            .collect();
        same(&format!("{groups} groups' runs"), &out, &want)?;
        let (least, most) = (out.iter().map(|r| r.len).min().unwrap(), out.iter().map(|r| r.len).max().unwrap());
        hold(most - least <= 1, &format!("{groups} groups' shares differ by {}", most - least))?;
        same("the slots covered", out.iter().map(|r| r.len).sum::<u64>(), 4_096)?;
    }
    // A table already holding runs is cleared first.
    runs(1, &mut out);
    same("one group's runs after others", out.len(), 0)
}

fn the_first_entry_holds_the_home_shares_rows_and_no_other() -> Result<(), String> {
    let s = seed();
    let (entry, _) = first_entry(&founding(4), &s.seed())?;
    let rows: Vec<(u16, Vec<u8>)> = read_back(&entry)?
        .into_iter()
        .filter_map(|r| if let Read::Row(sl, b) = r { Some((sl, b)) } else { None })
        .collect();
    hold(rows.iter().all(|(sl, _)| *sl < 1_024), "a row of another group's slot in the first entry")?;
    same("the rows", rows.into_iter().map(|(_, b)| b).collect::<Vec<_>>(), s.share(0, 1_024))
}

fn one_group_holds_every_seed_row_in_its_first_entry() -> Result<(), String> {
    let s = seed();
    let (entry, count) = first_entry(&founding(1), &s.seed())?;
    let rows = read_back(&entry)?.into_iter().filter(|r| matches!(r, Read::Row(..))).count();
    same("the rows", rows, s.rows.len())?;
    same("the count", u64::from(count), 6 + u64::try_from(s.rows.len()).unwrap())
}

fn the_home_table_takes_the_first_entry_whole() -> Result<(), String> {
    let mut want = Vec::new();
    runs(6, &mut want);
    let (entry, _) = first_entry(&founding(6), &seed().seed())?;
    let h = home_of(&entry)?;
    same("the members", h.members().iter().map(|m| m.peer).collect::<Vec<_>>(), vec![A])?;
    same("the settings' version", h.settings().map(|s| s.version), Some(1))?;
    same("the runs", h.runs(), &want[..])?;
    same("the version", h.version(), 1)?;
    same("the first entry", h.first(), Some(FIRST))?;
    for g in 0..6 {
        let r = h.record(g).ok_or(format!("no record of group {g}"))?;
        same("a record", (r.voters, r.leader, r.placement, r.placed, r.at), (&[A][..], A, &[A][..], false, 0))?;
    }
    same("a seventh group", h.record(6).is_some(), false)?;
    let own = own_of(0, FIRST, &entry)?;
    same("the home group's own placement", own.placement(), &[A][..])
}

fn a_size_hint_of_no_group_or_past_4096_is_refused() -> Result<(), String> {
    for groups in [0, 4_097, u16::MAX] {
        let mut out = vec![1, 2, 3];
        let got = kernel::found::first_entry(&founding(groups), &Seed::none(), &mut out);
        same("the answer", got, Err(Bad::Groups))?;
        same("the buffer", out, vec![1, 2, 3])?;
    }
    let (entry, _) = first_entry(&founding(4_096), &Seed::none())?;
    same("4,096 groups' records", read_back(&entry)?.len(), 5 + 4_096)
}

fn a_seed_record_that_is_no_data_change_is_refused() -> Result<(), String> {
    let mut bytes = super::row(1, 1);
    bytes.extend(outcome_record(2));
    same("an outcome", Seed::new(&bytes).map(|s| s.len()), Err(Bad::NotChange))?;
    let system = group_record(1, GroupKind::Founding, 0, &[A], A, &[A], 0);
    hold(matches!(Seed::new(&system), Err(Bad::Seed(_))), "a system record read as a seed row")?;
    let mut cut = super::row(1, 1);
    cut.pop();
    hold(matches!(Seed::new(&cut), Err(Bad::Seed(_))), "a cut record read as a seed row")?;
    let good = Rows::of(&[5, 6, 7]);
    same("a good seed's rows", good.seed().len(), 3)?;
    same("no seed", (Seed::none().len(), Seed::none().is_empty()), (0, true))
}

/// A seed of `n` rows of 100 KB, each in slot `slot`'s group of `groups`
/// groups.
fn big(n: u64, slot: u16) -> Vec<u8> {
    let number = super::numbers_by_slot()[usize::from(slot)];
    let value = vec![7u8; 100_000];
    let mut bytes = Vec::new();
    for _ in 0..n {
        bytes.extend(row_of(number, &value));
    }
    bytes
}

fn a_first_entry_past_a_batch_is_refused_and_nothing_kept() -> Result<(), String> {
    let bytes = big(11, 5);
    let s = Seed::new(&bytes).map_err(|e| format!("{e:?}"))?;
    let mut out = vec![9, 9];
    same("past 1 MiB", kernel::found::first_entry(&founding(2), &s, &mut out), Err(Bad::TooLarge))?;
    same("the buffer", out, vec![9, 9])?;
    // Ten rows fit.
    let ten = big(10, 5);
    let s = Seed::new(&ten).map_err(|e| format!("{e:?}"))?;
    bad(kernel::found::first_entry(&founding(2), &s, &mut Vec::new())).map(|_| ())?;
    // The same eleven rows in another group's share are that group's
    // weight: the first entry fits, and the founding check refuses.
    let other = big(11, 4_000);
    let s = Seed::new(&other).map_err(|e| format!("{e:?}"))?;
    bad(kernel::found::first_entry(&founding(2), &s, &mut Vec::new())).map(|_| ())?;
    same("the check of another group's share past a batch", check(&founding(2), &s), Err(Bad::TooLarge))
}

fn an_entry_goes_after_what_the_buffer_holds() -> Result<(), String> {
    let s = seed();
    let f = founding(3);
    let (alone, count) = first_entry(&f, &s.seed())?;
    page_first_entry(&f, &s, &alone, count)?;
    let mut out = vec![1, 2, 3];
    same("the count", bad(kernel::found::first_entry(&f, &s.seed(), &mut out))?, count)?;
    same("the buffer's start", &out[..3], &[1, 2, 3][..])?;
    same("the entry after it", &out[3..], &alone[..])?;
    let h = home_of(&alone)?;
    let (opened, count) = opening(&h, 1, &s.seed())?;
    let mut out = vec![4];
    same("an opening's count", bad(kernel::found::opening(&h, 1, &s.seed(), &mut out))?, count)?;
    same("the opening after it", (&out[..1], &out[1..]), (&[4][..], &opened[..]))
}

/// A batch's room: 1 MiB less the batch's head and checksum (SHAPES 5.3).
const ROOM: usize = (1 << 20) - 55;

/// An entry of exactly a batch's room is made, and one byte more is
/// refused, the home group's first entry and an opening alike; the check
/// agrees each time.
fn an_entry_of_exactly_a_batchs_room_is_made() -> Result<(), String> {
    let number = super::numbers_by_slot()[3_000];
    let ten = big(10, 3_000);
    let probe = row_of(number, &[7; 20_000]);
    // The bytes a row of this size adds past its value.
    let over = probe.len() - 20_000;
    for groups in [1, 2] {
        let s = Seed::new(&ten).map_err(|e| format!("{e:?}"))?;
        let (entry, _) = first_entry(&founding(groups), &Seed::none())?;
        let h = home_of(&entry)?;
        let make = |s: &Seed<'_>, out: &mut Vec<u8>| match groups {
            1 => kernel::found::first_entry(&founding(1), s, out),
            _ => kernel::found::opening(&h, 1, s, out),
        };
        let mut base = Vec::new();
        bad(make(&s, &mut base))?;
        for extra in [0, 1] {
            let mut bytes = ten.clone();
            bytes.extend(row_of(number, &vec![7; ROOM - base.len() - over + extra]));
            let s = Seed::new(&bytes).map_err(|e| format!("{e:?}"))?;
            let mut out = Vec::new();
            let made = make(&s, &mut out);
            let what = format!("{groups} groups, {extra} byte past the room");
            match extra {
                0 => same(&what, (made.is_ok(), out.len()), (true, ROOM))?,
                _ => same(&what, (made, out.len()), (Err(Bad::TooLarge), 0))?,
            }
            same(&format!("{what}: the check"), check(&founding(groups), &s), made.map(|_| ()))?;
        }
    }
    Ok(())
}

// ---- The founding check ----

/// The founding check weighs every group's entry: a share past a batch's
/// room in the home group or in any other refuses, ten rows of 100 KB fit
/// in any group, and a size hint out of 1 to 4,096 is refused.
fn the_check_refuses_any_groups_share_past_a_batch() -> Result<(), String> {
    for (groups, slot) in [(1, 3_000), (2, 5), (2, 3_000), (3, 2_000), (16, 4_095)] {
        let eleven = big(11, slot);
        let s = Seed::new(&eleven).map_err(|e| format!("{e:?}"))?;
        same(
            &format!("{groups} groups, eleven rows in slot {slot}"),
            check(&founding(groups), &s),
            Err(Bad::TooLarge),
        )?;
        let ten = big(10, slot);
        let s = Seed::new(&ten).map_err(|e| format!("{e:?}"))?;
        same(&format!("{groups} groups, ten rows in slot {slot}"), check(&founding(groups), &s), Ok(()))?;
    }
    for groups in [0, 4_097] {
        same("a size hint", check(&founding(groups), &Seed::none()), Err(Bad::Groups))?;
    }
    same("4,096 groups, a row in every slot", check(&founding(4_096), &seed().seed()), Ok(()))
}

/// Whether the first entry and every other group's opening of `groups`
/// groups with `seed` are made.
fn entries_made(groups: u16, seed: &Seed<'_>) -> Result<bool, String> {
    let mut out = Vec::new();
    if kernel::found::first_entry(&founding(groups), seed, &mut out).is_err() {
        return Ok(false);
    }
    let h = home_of(&out)?;
    Ok((1..groups).all(|g| kernel::found::opening(&h, g, seed, &mut Vec::new()).is_ok()))
}

/// The check passes exactly when the first entry and every opening are
/// made, across group counts and the 1 MiB line.
fn the_check_and_the_entries_agree() -> Result<(), String> {
    for groups in [1, 2, 3, 16] {
        for slot in [0, 1_000, 2_100, 4_095] {
            for n in [9, 10, 11] {
                let rows = big(n, slot);
                let s = Seed::new(&rows).map_err(|e| format!("{e:?}"))?;
                let made = entries_made(groups, &s)?;
                same(&format!("{groups} groups, {n} rows in slot {slot}"), check(&founding(groups), &s).is_ok(), made)?;
            }
        }
    }
    Ok(())
}

/// An opener on one box with the check's answer founds only a founding
/// whose first entry and every opening are made, so the store never holds a
/// name that never opens whole.
fn no_name_is_stored_that_cannot_be_founded() -> Result<(), String> {
    for (groups, n, slot) in [(2, 11, 3_000), (2, 11, 5), (1, 11, 9), (3, 12, 4_000), (2, 10, 3_000)] {
        let rows = big(n, slot);
        let s = Seed::new(&rows).map_err(|e| format!("{e:?}"))?;
        let mut r = Run::checked(T0, Dir::Nothing, Held::Nothing, true, check(&founding(groups), &s), id(5));
        r.step(T0 + 1, In::Written(id(5)));
        let found = r.step(T0 + 2, In::Stored(id(5))) == Out::Found(id(5));
        let asked = r.outs.iter().any(|o| matches!(o, Out::Write(_) | Out::Create(_)));
        let made = entries_made(groups, &s)?;
        hold(
            !asked || made,
            &format!("{groups} groups, {n} rows in slot {slot}: the store was asked for a founding never made whole"),
        )?;
        same(&format!("{groups} groups, {n} rows in slot {slot}: founded"), found, made)?;
    }
    Ok(())
}

// ---- The first voter, and who makes each group ----

fn the_first_voter_is_the_listed_machine_of_fewest_groups() -> Result<(), String> {
    same("the least loaded", first_voter(&[(A, 5), (B, 3), (C, 1), (D, 2)]), Some(C))?;
    same("a tie to the lower peer id", first_voter(&[(D, 2), (C, 2), (B, 4)]), Some(C))?;
    same("the lowest id not least loaded", first_voter(&[(A, 9), (D, 0)]), Some(D))?;
    same("none listed", first_voter(&[]), None)
}

fn first_voters_spread_as_groups_are_made() -> Result<(), String> {
    let mut listed = vec![(A, 3), (B, 0), (C, 1), (D, 0)];
    for _ in 0..40 {
        let v = first_voter(&listed).ok_or("no voter")?;
        for (p, load) in &mut listed {
            if *p == v {
                *load += 1;
            }
        }
        let (least, most) = (listed.iter().map(|l| l.1).min().unwrap(), listed.iter().map(|l| l.1).max().unwrap());
        if listed.iter().all(|l| l.1 >= 3) {
            hold(most - least <= 1, &format!("the counts {listed:?}"))?;
        }
    }
    same("the counts", listed.iter().map(|l| l.1).collect::<Vec<_>>(), vec![11, 11, 11, 11])
}

fn every_group_s_first_voter_at_founding_is_the_founder() -> Result<(), String> {
    for founder in [A, D] {
        let (entry, _) = first_entry(&founding_by(founder, 9), &Seed::none())?;
        let h = home_of(&entry)?;
        for g in 0..9 {
            let r = h.record(g).ok_or("no record")?;
            same("the first voter", (r.voters, r.leader), (&[founder][..], founder))?;
        }
    }
    Ok(())
}

fn only_the_machine_a_record_names_makes_the_group() -> Result<(), String> {
    let (entry, _) = first_entry(&founding(4), &Seed::none())?;
    let h = home_of(&entry)?;
    same("the founder makes", makes(&h, A, none_held).collect::<Vec<_>>(), vec![1, 2, 3])?;
    for p in [B, C, D] {
        same("another makes", makes(&h, p, none_held).count(), 0)?;
    }
    let (one, _) = first_entry(&founding(1), &Seed::none())?;
    same("one group: none made", makes(&home_of(&one)?, A, none_held).count(), 0)
}

fn a_group_placed_or_updated_is_made_no_more() -> Result<(), String> {
    let (entry, _) = first_entry(&founding(4), &Seed::none())?;
    let mut h = home_of(&entry)?;
    let placed = group_record(2, GroupKind::FirstPlacement, 0, &[], 0, &[A, B, C], 0);
    h.apply(2, &placed).map_err(|e| format!("{e:?}"))?;
    same("after a first placement", makes(&h, A, none_held).collect::<Vec<_>>(), vec![1, 3])?;
    let update = group_record(3, GroupKind::Update, 0, &[A], A, &[A], 9);
    h.apply(3, &update).map_err(|e| format!("{e:?}"))?;
    same("after an update", makes(&h, A, none_held).collect::<Vec<_>>(), vec![1])
}

/// A first entry by hand: the founding's of one group by A, but for a
/// slot table of `voters.len()` groups and a founding record of each, its
/// voter and placement as given.
fn by_hand(voters: &[(u16, u64, &[u64])]) -> Result<Home, String> {
    let (entry, _) = first_entry(&founding(1), &Seed::none())?;
    let mut h = Home::new();
    for r in read_back(&entry)? {
        if let Read::System(b) = r {
            if !matches!(super::body(&b), wire::system::Body::Group(_) | wire::system::Body::SlotTable(_)) {
                h.apply(FIRST, &b).map_err(|e| format!("{e:?}"))?;
            }
        }
    }
    let mut table = Vec::new();
    let groups = u16::try_from(voters.len()).unwrap();
    runs(groups, &mut table);
    let mut body = Vec::new();
    wire::system::put_slot_table(&mut body, &table);
    let mut rec = Vec::new();
    wire::system::put_record(&mut rec, &body, &[]);
    h.apply(FIRST, &rec).map_err(|e| format!("{e:?}"))?;
    for &(g, v, placement) in voters {
        let r = group_record(g, GroupKind::Founding, 0, &[v], v, placement, 0);
        h.apply(FIRST, &r).map_err(|e| format!("{e:?}"))?;
    }
    Ok(h)
}

fn a_record_naming_another_voter_makes_nothing_here() -> Result<(), String> {
    let h = by_hand(&[(0, A, &[A]), (1, B, &[B]), (2, A, &[A])])?;
    same("A makes", makes(&h, A, none_held).collect::<Vec<_>>(), vec![2])?;
    same("B makes", makes(&h, B, none_held).collect::<Vec<_>>(), vec![1])
}

fn a_founding_record_in_a_later_entry_makes_nothing() -> Result<(), String> {
    let (entry, _) = first_entry(&founding(3), &Seed::none())?;
    let mut h = home_of(&entry)?;
    // A later home leader writes a founding record again, naming itself.
    let again = group_record(1, GroupKind::Founding, 0, &[B], B, &[B], 0);
    h.apply(7, &again).map_err(|e| format!("{e:?}"))?;
    same("B makes", makes(&h, B, none_held).count(), 0)?;
    same("A makes", makes(&h, A, none_held).collect::<Vec<_>>(), vec![1, 2])
}

/// A crash after a group's copy was made and before its opening was
/// flushed: `makes` lists it again, so Node takes the copy and proposes
/// the opening; a group whose opening the journal holds is made no more.
fn a_copy_with_no_opening_is_made_again() -> Result<(), String> {
    let (entry, _) = first_entry(&founding(4), &Seed::none())?;
    let h = home_of(&entry)?;
    let held = |g| match g {
        1 => Held::First,
        2 => Held::Copy,
        _ => Held::Nothing,
    };
    same("the founder makes", makes(&h, A, held).collect::<Vec<_>>(), vec![2, 3])?;
    same("every opening held", makes(&h, A, |_| Held::First).count(), 0)?;
    same("every copy with no opening", makes(&h, A, |_| Held::Copy).collect::<Vec<_>>(), vec![1, 2, 3])?;
    same("another makes none", makes(&h, B, |_| Held::Copy).count(), 0)
}

// ---- Each group's opening ----

fn an_opening_holds_its_placement_then_its_shares_rows() -> Result<(), String> {
    let s = seed();
    let (entry, _) = first_entry(&founding(4), &s.seed())?;
    let h = home_of(&entry)?;
    for g in 1..4 {
        let (o, count) = opening(&h, g, &s.seed())?;
        page_opening(g, 4, &[A], &s, &o, count).map_err(|e| format!("group {g}: {e}"))?;
        let own = own_of(g, 1, &o)?;
        same("the group's own placement", own.placement(), &[A][..])?;
    }
    Ok(())
}

fn every_seed_row_lands_once_in_the_group_of_its_slot() -> Result<(), String> {
    let s = seed();
    for groups in [1, 2, 3, 5, 64, 4_096] {
        whole(A, groups, &s, &[B, C]).map_err(|e| format!("{groups} groups: {e}"))?;
    }
    Ok(())
}

fn an_opening_of_the_home_group_or_no_group_is_refused() -> Result<(), String> {
    let (entry, _) = first_entry(&founding(3), &Seed::none())?;
    let h = home_of(&entry)?;
    for g in [0, 3, 4_000] {
        let mut out = vec![5];
        same("the answer", kernel::found::opening(&h, g, &Seed::none(), &mut out), Err(Bad::Group))?;
        same("the buffer", out, vec![5])?;
    }
    same("on an empty table", kernel::found::opening(&Home::new(), 1, &Seed::none(), &mut Vec::new()), Err(Bad::Group))
}

fn an_opening_names_the_placement_its_record_names() -> Result<(), String> {
    let h = by_hand(&[(0, A, &[A]), (1, A, &[A, C, B])])?;
    let (o, _) = opening(&h, 1, &Seed::none())?;
    let read = read_back(&o)?;
    let [Read::System(b)] = &read[..] else { return Err(format!("the opening holds {} records", read.len())) };
    let wire::system::Body::Placement(p) = super::body(b) else { return Err("no placement".into()) };
    same("the placement", p.iter().collect::<Vec<_>>(), vec![A, C, B])
}

/// A table whose run at a group's number names another group is read
/// whole: each opening takes every run of its group, two here, and only
/// those.
fn an_opening_reads_a_table_in_another_order_whole() -> Result<(), String> {
    let s = seed();
    let (entry, _) = first_entry(&founding(3), &s.seed())?;
    let mut h = home_of(&entry)?;
    // Group 2 holds slots 100 to 999, group 1 slots 1,000 to 2,999 and
    // 3,500 to 4,095, group 0 the rest.
    let table = [
        SlotRun { first: 0, len: 100, group: 0 },
        SlotRun { first: 100, len: 900, group: 2 },
        SlotRun { first: 1_000, len: 2_000, group: 1 },
        SlotRun { first: 3_000, len: 500, group: 0 },
        SlotRun { first: 3_500, len: 596, group: 1 },
    ];
    let mut body = Vec::new();
    wire::system::put_slot_table(&mut body, &table);
    let mut rec = Vec::new();
    wire::system::put_record(&mut rec, &body, &[]);
    h.apply(2, &rec).map_err(|e| format!("{e:?}"))?;
    for (g, shares) in [(1u16, vec![(1_000u64, 3_000u64), (3_500, 4_096)]), (2, vec![(100, 1_000)])] {
        let (o, count) = opening(&h, g, &s.seed())?;
        let want: Vec<Vec<u8>> = shares.iter().flat_map(|&(a, b)| s.share(a, b)).collect();
        hold(shares.iter().all(|&(a, b)| !s.share(a, b).is_empty()), "a run with no seed row")?;
        let got: Vec<Vec<u8>> =
            read_back(&o)?.into_iter().skip(1).map(|r| if let Read::Row(_, b) = r { b } else { Vec::new() }).collect();
        same(&format!("group {g}'s rows"), got, want)?;
        same(
            &format!("group {g}'s records"),
            u64::from(count),
            1 + shares.iter().map(|&(a, b)| u64::try_from(s.share(a, b).len()).unwrap()).sum::<u64>(),
        )?;
    }
    Ok(())
}

fn an_opening_past_a_batch_is_refused_and_nothing_kept() -> Result<(), String> {
    let (entry, _) = first_entry(&founding(2), &Seed::none())?;
    let h = home_of(&entry)?;
    let bytes = big(11, 3_000);
    let s = Seed::new(&bytes).map_err(|e| format!("{e:?}"))?;
    let mut out = vec![8];
    same("past 1 MiB", kernel::found::opening(&h, 1, &s, &mut out), Err(Bad::TooLarge))?;
    same("the buffer", out, vec![8])?;
    let ten = big(10, 3_000);
    let s = Seed::new(&ten).map_err(|e| format!("{e:?}"))?;
    same("ten rows", bad(kernel::found::opening(&h, 1, &s, &mut Vec::new()))?, 11)
}

// ---- The founding models' findings ----

/// `models/founding` finding 7 (a), `OnceSlot` (f10, f11): the slot table
/// is in the first entry, and each group opens only its own share.
fn the_model_each_group_opens_only_its_own_share() -> Result<(), String> {
    let s = seed();
    let (entry, _) = first_entry(&founding(5), &s.seed())?;
    let h = home_of(&entry)?;
    same("the table", h.runs().len(), 5)?;
    for g in 0..5u16 {
        let bytes = if g == 0 { entry.clone() } else { opening(&h, g, &s.seed())?.0 };
        for r in read_back(&bytes)? {
            if let Read::Row(slot, _) = r {
                same("the group of an opened slot", h.group_of(slot), g)?;
            }
        }
    }
    Ok(())
}

/// Finding 7 (b), `SeedOnce` (f12), and `f-homefirst`: the first entry
/// applies the home group's own share of the seed, and no row of another
/// group's slots.
fn the_model_the_first_entry_applies_no_other_groups_row() -> Result<(), String> {
    let s = seed();
    for groups in [2, 3, 8] {
        let (entry, _) = first_entry(&founding(groups), &s.seed())?;
        let h = home_of(&entry)?;
        let rows: Vec<u16> = read_back(&entry)?
            .into_iter()
            .filter_map(|r| if let Read::Row(sl, _) = r { Some(sl) } else { None })
            .collect();
        hold(rows.iter().all(|&sl| h.group_of(sl) == 0), "a row of another group in the first entry")?;
        same("the home share's rows", rows.len(), s.share(0, page_first(1, u64::from(groups))).len())?;
    }
    Ok(())
}

/// Finding 7 (c), `OneLog` (f06, f07, f21): only the machine a group
/// record names makes the group, and only once.
fn the_model_only_the_named_machine_makes_a_group_once() -> Result<(), String> {
    let (entry, _) = first_entry(&founding(3), &Seed::none())?;
    let mut h = home_of(&entry)?;
    let all: Vec<(u64, Vec<u16>)> = [A, B, C].iter().map(|&p| (p, makes(&h, p, none_held).collect())).collect();
    same("who makes", all, vec![(A, vec![1, 2]), (B, vec![]), (C, vec![])])?;
    for g in 1..3 {
        let placed = group_record(g, GroupKind::FirstPlacement, 0, &[], 0, &[A, B, C], 0);
        h.apply(2, &placed).map_err(|e| format!("{e:?}"))?;
    }
    same("made once", makes(&h, A, none_held).count(), 0)
}

/// `models/heal-founding`'s home first: no group is made before the home
/// group's first entry is applied.
fn the_model_no_group_is_made_before_the_home_group() -> Result<(), String> {
    same("on an empty table", makes(&Home::new(), A, none_held).count(), 0)
}

// ---- The born copy ----

/// An `APPEND` a leader sends makes a copy with entries or none, a
/// heartbeat among them (SHAPES 7.4's flag bit 0), and so does a
/// snapshot's first chunk.
fn any_leaders_append_or_a_first_chunk_makes_a_copy() -> Result<(), String> {
    hold(born(Frame::Entries, 1, 0, None, true, true), "an append of entries made none")?;
    hold(born(Frame::Heartbeat, 3, 0, None, true, true), "a heartbeat made none")?;
    hold(born(Frame::First, 7, 0, None, true, true), "a first chunk made none")
}

/// A read index ask is a follower's, a later chunk lacks the snapshot's
/// head, and any other frame starts nothing.
fn no_other_frame_makes_a_copy() -> Result<(), String> {
    for f in [Frame::ReadIndex, Frame::Chunk, Frame::Other] {
        hold(!born(f, 5, 0, None, true, true), &format!("{f:?} made a copy"))?;
    }
    Ok(())
}

/// The port run with the born check (`founds/port.rs`): with the
/// leader's first append to its new learner lost, a heartbeat makes the
/// learner's copy, and the copy then takes the leader's whole log; with
/// nothing lost, the first append makes it.
fn a_lost_first_append_leaves_no_learner_unborn() -> Result<(), String> {
    let r = super::port::lost(true, 30);
    hold(r.lost, "no first append was lost")?;
    let Some((frame, _)) = r.born else { return Err(format!("the learner was never born: {r:?}")) };
    same("the frame that made the copy", frame, Frame::Heartbeat)?;
    hold(r.last.0 > 1 && r.last.1 == r.last.0, &format!("the copy is behind the leader: {r:?}"))?;
    let r = super::port::lost(false, 30);
    same("the frame that made the copy, nothing lost", r.born.map(|b| b.0), Some(Frame::Entries))?;
    same("the frames dropped, nothing lost", r.dropped, 0)?;
    hold(r.last.1 == r.last.0, &format!("the copy is behind the leader, nothing lost: {r:?}"))
}

fn term_0_no_link_or_no_room_makes_no_copy() -> Result<(), String> {
    for f in [Frame::Entries, Frame::First] {
        hold(!born(f, 0, 0, None, true, true), "term 0 made a copy")?;
        hold(!born(f, 3, 0, None, false, true), "a frame on no live link made a copy")?;
        hold(!born(f, 3, 0, None, true, false), "a frame with no room made a copy")?;
    }
    Ok(())
}

/// A leader of an old incarnation, cut off since a recovery, makes no
/// copy on a server that knows the group's newer one; a frame at or above
/// the known incarnation, or with none known, does.
fn a_frame_below_the_known_incarnation_makes_no_copy() -> Result<(), String> {
    for f in [Frame::Entries, Frame::Heartbeat, Frame::First] {
        hold(!born(f, 9, 1, Some(2), true, true), &format!("{f:?} of incarnation 1, 2 known, made a copy"))?;
        hold(!born(f, 9, 0, Some(5), true, true), &format!("{f:?} of incarnation 0, 5 known, made a copy"))?;
        hold(born(f, 2, 2, Some(2), true, true), &format!("{f:?} of the known incarnation made none"))?;
        hold(born(f, 2, 3, Some(2), true, true), &format!("{f:?} above the known incarnation made none"))?;
        hold(born(f, 2, 7, None, true, true), &format!("{f:?} with none known made none"))?;
    }
    Ok(())
}

fn a_snapshot_message_is_read_as_its_frame() -> Result<(), String> {
    let mut peers = Vec::new();
    put_peers(&mut peers, &[A, B]);
    let voters = Reader::new(&peers).peers().map_err(|e| format!("{e:?}"))?;
    let mut none = Vec::new();
    put_peers(&mut none, &[]);
    let learners = Reader::new(&none).peers().map_err(|e| format!("{e:?}"))?;
    let head = Head { group: Group { resource: id(1), group: 2 }, incarnation: 0, from: A, to: B, term: 3 };
    let first = SnapshotHead { index: 9, term: 3, voters, learners, size: 100 };
    let m = |verb| Message { head, verb };
    let chunk = |first| Verb::Snapshot(Snapshot::Chunk { first, last: false, place: 0, bytes: &[] });
    same("a first chunk", Frame::of(&m(chunk(Some(first)))), Frame::First)?;
    same("a later chunk", Frame::of(&m(chunk(None))), Frame::Chunk)?;
    same("the word that its rows did not come", Frame::of(&m(Verb::Snapshot(Snapshot::Lost))), Frame::Chunk)?;
    same("a transfer", Frame::of(&m(Verb::Transfer)), Frame::Other)?;
    same("a repair", Frame::of(&m(Verb::Repair { index: 1, term: 1 })), Frame::Other)
}

fn a_born_copy_votes_only_once_a_config_names_it() -> Result<(), String> {
    hold(!votes(&[], &[], B), "a copy with no config votes")?;
    hold(!votes(&[A, C], &[], B), "a copy its config leaves out votes")?;
    hold(votes(&[A, B, C], &[], B), "a voter its config names does not vote")?;
    // A learner may be a voter whose promotion it has not applied yet.
    hold(votes(&[A], &[B, C], B), "a learner its config names does not vote")
}

// ---- Drawn runs ----

fn drawn_runs_found_one_id_a_name() -> Result<(), String> {
    none("not one first entry of the stored id", &standard().ids)
}

fn drawn_runs_end_with_every_opener_holding_the_id() -> Result<(), String> {
    none("an opener not holding the id", &standard().ends)
}

fn drawn_runs_never_found_from_a_dir_that_holds_the_id() -> Result<(), String> {
    none("an opener with the id in its dir founding", &standard().held)
}

fn drawn_runs_never_found_across_boxes() -> Result<(), String> {
    none("an opener across boxes founding", &standard().boxes)
}

fn drawn_runs_first_entries_read_back_as_the_page_says() -> Result<(), String> {
    let found = drawn(300, 80);
    none("a founding the page does not say", &found.entries)
}

fn drawn_runs_ask_nothing_a_failed_check_refuses() -> Result<(), String> {
    none("a write, a create or a found with the founding check failed", &standard().unfit)
}

/// The runs reach each case the checks above need: an adopter, a check
/// across boxes, lives that start with the id, with a founded candidate,
/// with a home copy and no first entry, and with a stored one not founded,
/// lost and late answers, empty listings, opens the founding check
/// refused, lives the one-box check sent across boxes, settings naming an
/// own host in other letters, and checks every listed address failed.
fn drawn_runs_reach_each_case() -> Result<(), String> {
    let r = standard().reached;
    let all = [
        ("adopted", r.adopted),
        ("checked", r.checked),
        ("held", r.held),
        ("founded", r.founded),
        ("copied", r.copied),
        ("between", r.between),
        ("lost", r.lost),
        ("late", r.late),
        ("unlisted", r.unlisted),
        ("refused", r.refused),
        ("another", r.another),
        ("cased", r.cased),
        ("failed", r.failed),
    ];
    match all.iter().find(|(_, n)| *n == 0) {
        Some((what, _)) => Err(format!("no run reached {what}: {all:?}")),
        None => Ok(()),
    }
}
