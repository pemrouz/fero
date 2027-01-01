//! The rows of the home records, each named for what it holds. The ids
//! that turn a row red when switched off are named in
//! `tests/home.rs`.

use kernel::home::{moved, Applied, Dropping, Home, Own};
use kernel::members::{Fx, Machines, Opts, Roll, Who};
use wire::system::DropStep::{Closed, Gone, Told};
use wire::system::GroupKind;
use wire::Refused;

use super::*;

/// Every row, by name.
pub const ROWS: Table = &[
    ("the_first_entry_makes_every_record", the_first_entry_makes_every_record),
    ("each_apply_tells_what_moved", each_apply_tells_what_moved),
    ("the_first_entry_is_the_first_the_table_takes", the_first_entry_is_the_first_the_table_takes),
    ("a_founding_record_in_a_later_entry_changes_nothing", a_founding_record_in_a_later_entry_changes_nothing),
    ("a_second_founding_record_of_one_group_changes_nothing", a_second_founding_record_of_one_group_changes_nothing),
    ("a_record_of_a_group_with_no_record_changes_nothing", a_record_of_a_group_with_no_record_changes_nothing),
    ("a_first_placement_picks_its_least_preferred_machine", a_first_placement_picks_its_least_preferred_machine),
    ("the_order_breaks_ties_by_the_lower_peer_id", the_order_breaks_ties_by_the_lower_peer_id),
    ("first_placements_spread_the_preferred_members", first_placements_spread_the_preferred_members),
    ("the_picks_stay_spread_at_every_step", the_picks_stay_spread_at_every_step),
    ("the_order_counts_the_groups_own_preferred_member", the_order_counts_the_groups_own_preferred_member),
    ("a_lead_hint_before_the_first_placement_is_kept", a_lead_hint_before_the_first_placement_is_kept),
    ("a_hint_the_placement_leaves_out_is_picked_again", a_hint_the_placement_leaves_out_is_picked_again),
    ("a_second_proposal_changes_nothing", a_second_proposal_changes_nothing),
    ("a_first_placement_is_taken_once", a_first_placement_is_taken_once),
    (
        "a_first_placement_after_a_longer_update_changes_nothing",
        a_first_placement_after_a_longer_update_changes_nothing,
    ),
    ("a_first_placement_of_every_listed_machine_picks", a_first_placement_of_every_listed_machine_picks),
    (
        "a_placement_no_longer_than_the_founders_changes_nothing",
        a_placement_no_longer_than_the_founders_changes_nothing,
    ),
    ("the_counts_follow_each_pick", the_counts_follow_each_pick),
    ("an_update_makes_the_record_its_groups_config", an_update_makes_the_record_its_groups_config),
    ("a_late_or_doubled_update_changes_nothing", a_late_or_doubled_update_changes_nothing),
    (
        "an_update_with_a_shorter_placement_takes_its_config_alone",
        an_update_with_a_shorter_placement_takes_its_config_alone,
    ),
    ("an_update_never_undoes_a_lead_hint", an_update_never_undoes_a_lead_hint),
    (
        "an_update_whose_placement_keeps_the_preferred_member_keeps_it",
        an_update_whose_placement_keeps_the_preferred_member_keeps_it,
    ),
    (
        "an_update_whose_placement_drops_the_preferred_member_picks_its_first",
        an_update_whose_placement_drops_the_preferred_member_picks_its_first,
    ),
    ("an_update_makes_no_first_pick", an_update_makes_no_first_pick),
    ("an_update_of_a_higher_incarnation_is_taken_whole", an_update_of_a_higher_incarnation_is_taken_whole),
    ("an_entry_of_a_lower_incarnation_changes_nothing", an_entry_of_a_lower_incarnation_changes_nothing),
    ("only_an_update_raises_the_incarnation", only_an_update_raises_the_incarnation),
    ("a_lead_hint_sets_the_preferred_member", a_lead_hint_sets_the_preferred_member),
    ("an_update_keeps_a_hint_outside_the_placement", an_update_keeps_a_hint_outside_the_placement),
    (
        "a_removed_copy_may_delete_once_the_record_leaves_it_out",
        a_removed_copy_may_delete_once_the_record_leaves_it_out,
    ),
    ("a_copy_added_after_the_records_at_is_not_removed", a_copy_added_after_the_records_at_is_not_removed),
    ("the_members_record_is_taken_whole_each_time", the_members_record_is_taken_whole_each_time),
    ("the_members_record_feeds_a_table_of_machines", the_members_record_feeds_a_table_of_machines),
    ("the_slot_table_gives_each_slot_its_group", the_slot_table_gives_each_slot_its_group),
    ("the_settings_and_the_version_are_the_latest_written", the_settings_and_the_version_are_the_latest_written),
    ("a_recover_of_the_home_group_raises_its_incarnation", a_recover_of_the_home_group_raises_its_incarnation),
    ("a_groups_own_records_keep_the_latest_with_their_index", a_groups_own_records_keep_the_latest_with_their_index),
    ("a_drop_is_kept_step_by_step", a_drop_is_kept_step_by_step),
    ("the_home_groups_records_feed_both_tables", the_home_groups_records_feed_both_tables),
    ("a_record_that_does_not_read_changes_nothing", a_record_that_does_not_read_changes_nothing),
    ("the_records_in_force_make_the_tables_again", the_records_in_force_make_the_tables_again),
    ("the_table_follows_the_pages_model", the_table_follows_the_pages_model),
    ("two_copies_fed_one_log_hold_one_table", two_copies_fed_one_log_hold_one_table),
    ("a_count_at_zero_is_no_count", a_count_at_zero_is_no_count),
];

/// Founding's first entry makes every record: the members, the settings,
/// the slot table, the version and each group's record, as written.
fn the_first_entry_makes_every_record() -> Result<(), String> {
    let h = founded(4)?;
    same("the first entry", h.first(), Some(FIRST))?;
    same("the members", h.members().iter().map(|m| m.peer).collect::<Vec<_>>(), vec![A])?;
    let m = h.member(A).ok_or("no member A")?;
    same("A's address", m.address.as_str(), "127.0.0.1:7001")?;
    same("A's name and disk", (m.name, m.disk, m.gone), (name_of(A), disk_of(A), false))?;
    same("the settings version", h.settings().map(|s| s.version), Some(1))?;
    same("the slot table's runs", h.runs().len(), 4)?;
    same("the version", h.version(), 1)?;
    for g in 0..4 {
        let r = rec(&h, g)?;
        same(&format!("group {g}'s voters"), r.voters, &[A][..])?;
        same(&format!("group {g}'s placement"), r.placement, &[A][..])?;
        same(&format!("group {g}'s leader"), r.leader, A)?;
        same(&format!("group {g}'s preferred member"), r.preferred, 0)?;
        same(&format!("group {g}'s incarnation and at"), (r.incarnation, r.at), (0, 0))?;
        hold(!r.placed, "no first placement taken at founding")?;
    }
    same("groups", h.groups().map(|(g, _)| g).collect::<Vec<_>>(), vec![0, 1, 2, 3])?;
    hold(h.record(4).is_none(), "group 4 has no record")
}

/// Each apply tells what moved, and nothing when nothing did.
fn each_apply_tells_what_moved() -> Result<(), String> {
    let mut h = Home::new();
    same("members", apply(&mut h, FIRST, &members(&[(A, "a:1", false)]))?, Applied::Members)?;
    same("the same members again", apply(&mut h, FIRST, &members(&[(A, "a:1", false)]))?, Applied::Nothing)?;
    same("settings", apply(&mut h, FIRST, &settings(1, 1, None))?, Applied::Settings)?;
    same("slots", apply(&mut h, FIRST, &even_slots(2))?, Applied::Slots)?;
    same("version", apply(&mut h, FIRST, &version(1))?, Applied::Version)?;
    let made = moved::MADE | moved::CONFIG | moved::LEADER | moved::PLACEMENT;
    same("founding", apply(&mut h, FIRST, &founding(1, &[A], &[A]))?, Applied::Group { group: 1, moved: made })?;
    let picked = moved::PLACEMENT | moved::PREFERRED;
    same(
        "a first placement",
        apply(&mut h, 2, &first_placement(1, 0, &[B, A, C]))?,
        Applied::Group { group: 1, moved: picked },
    )?;
    same("a second", apply(&mut h, 3, &first_placement(1, 0, &[B, A, C]))?, Applied::Nothing)?;
    let config = moved::CONFIG | moved::LEADER | moved::AT;
    same(
        "an update",
        apply(&mut h, 4, &update(1, 0, &[A, B, C], &[], B, &[A, B], 5))?,
        Applied::Group { group: 1, moved: config },
    )?;
    same("a hint", apply(&mut h, 5, &hint(1, 0, C))?, Applied::Group { group: 1, moved: moved::PREFERRED })?;
    same("the same hint", apply(&mut h, 6, &hint(1, 0, C))?, Applied::Nothing)?;
    same("a group's own record", apply(&mut h, 7, &placement(&[A, B, C]))?, Applied::Other)?;
    same("a fold version", apply(&mut h, 7, &fold(4, 1))?, Applied::Other)
}

/// The resource's first entry is the first the table takes a record from,
/// whatever its index.
fn the_first_entry_is_the_first_the_table_takes() -> Result<(), String> {
    let mut h = Home::new();
    for r in first_entry(2) {
        apply(&mut h, 7, &r)?;
    }
    same("the first entry", h.first(), Some(7))?;
    hold(h.record(1).is_some(), "group 1 made at 7")?;
    same("a founding record at 8", apply(&mut h, 8, &founding(2, &[A], &[A]))?, Applied::Again)?;
    hold(h.record(2).is_none(), "group 2 not made at 8")
}

/// `growth.5`: a group's record is written once. A founding record in a
/// later entry changes nothing, however much the record has moved since,
/// and the apply names it.
fn a_founding_record_in_a_later_entry_changes_nothing() -> Result<(), String> {
    let mut h = founded(3)?;
    apply(&mut h, 2, &first_placement(1, 0, &[A, B, C]))?;
    apply(&mut h, 3, &update(1, 0, &[A, B, C], &[], A, &[A, B, C], 9))?;
    // In the update's entry, so the table's index stays and the whole
    // table can be compared.
    let before = h.clone();
    same("founding again", apply(&mut h, 3, &founding(1, &[B], &[B]))?, Applied::Again)?;
    same("the record", rec(&h, 1)?, rec(&before, 1)?)?;
    same("groups that prefer A", h.prefers(A), 1)?;
    same("the table", h == before, true)
}

/// `growth.5`: a second founding record of one group in the first entry
/// changes nothing either, and the apply names it.
fn a_second_founding_record_of_one_group_changes_nothing() -> Result<(), String> {
    let mut h = founded(2)?;
    same("founding group 1 again", apply(&mut h, FIRST, &founding(1, &[B], &[B, C]))?, Applied::Again)?;
    same("group 1's voters", rec(&h, 1)?.voters, &[A][..])?;
    same("group 1's placement", rec(&h, 1)?.placement, &[A][..])
}

/// Only founding makes a record: a first placement, an update or a hint of
/// a group with no record changes nothing.
fn a_record_of_a_group_with_no_record_changes_nothing() -> Result<(), String> {
    let mut h = founded(2)?;
    let before = h.clone();
    same("a first placement", apply(&mut h, 2, &first_placement(5, 0, &[A, B, C]))?, Applied::Nothing)?;
    same("an update", apply(&mut h, 3, &update(5, 0, &[A], &[], A, &[A, B, C], 4))?, Applied::Nothing)?;
    same("a hint", apply(&mut h, 4, &hint(5, 0, B))?, Applied::Nothing)?;
    hold(h.record(5).is_none(), "group 5 has no record")?;
    same("groups that prefer A or B", (h.prefers(A), h.prefers(B)), (0, 0))?;
    same("the records", h.groups().count(), before.groups().count())
}

/// `handback.6`: a first placement is ordered least preferred first, and
/// its first machine picked. With no pick made yet, the lower peer id
/// first.
fn a_first_placement_picks_its_least_preferred_machine() -> Result<(), String> {
    let mut h = founded(3)?;
    apply(&mut h, 2, &first_placement(1, 0, &[C, B, A]))?;
    let r = rec(&h, 1)?;
    same("the placement", r.placement, &[A, B, C][..])?;
    same("the preferred member", r.preferred, A)?;
    apply(&mut h, 3, &first_placement(2, 0, &[C, A, B]))?;
    let r = rec(&h, 2)?;
    same("group 2's placement", r.placement, &[B, C, A][..])?;
    same("group 2's preferred member", r.preferred, B)
}

/// `handback.6`: machines preferred by as many groups go in peer id order,
/// lower first.
fn the_order_breaks_ties_by_the_lower_peer_id() -> Result<(), String> {
    let mut h = founded(4)?;
    apply(&mut h, 2, &hint(1, 0, C))?;
    apply(&mut h, 2, &hint(2, 0, A))?;
    // A and C are preferred by one group each, B, D and E by none.
    apply(&mut h, 3, &first_placement(3, 0, &[E, C, A, D, B]))?;
    same("the placement", rec(&h, 3)?.placement, &[B, D, E, A, C][..])?;
    same("the preferred member", rec(&h, 3)?.preferred, B)
}

/// `handback.6` with `handback.5`: groups whose placements first reach the
/// same three machines, in any order, are spread across them, each pick
/// counting every one before it.
fn first_placements_spread_the_preferred_members() -> Result<(), String> {
    let mut h = founded(7)?;
    let orders = [[C, B, A], [A, B, C], [B, C, A], [C, A, B], [A, C, B], [B, A, C]];
    let mut picks = Vec::new();
    for (k, order) in orders.iter().enumerate() {
        let g = u16::try_from(k).unwrap() + 1;
        apply(&mut h, 2, &first_placement(g, 0, order))?;
        picks.push(rec(&h, g)?.preferred);
    }
    same("the picks, in turn", picks, vec![A, B, C, A, B, C])?;
    same("groups that prefer each", (h.prefers(A), h.prefers(B), h.prefers(C)), (2, 2, 2))
}

/// The spread holds at every step, not only at rest: across 120 groups
/// whose placements first reach the same three machines, in drawn orders
/// and entries, no machine is preferred by more than one group more than
/// another.
fn the_picks_stay_spread_at_every_step() -> Result<(), String> {
    let mut h = founded(121)?;
    let mut d = Draw(17);
    let mut index = FIRST;
    for g in 1..=120u16 {
        index += d.below(2);
        let mut p = vec![A, B, C];
        for i in (1..3).rev() {
            p.swap(i, usize::try_from(d.below(u64::try_from(i).unwrap() + 1)).unwrap());
        }
        apply(&mut h, index, &first_placement(g, 0, &p))?;
        let counts = [h.prefers(A), h.prefers(B), h.prefers(C)];
        let (lo, hi) = (counts.iter().min().unwrap(), counts.iter().max().unwrap());
        if hi - lo > 1 {
            return Err(format!("after group {g}: groups that prefer A, B and C are {counts:?}"));
        }
    }
    same("groups that prefer each", (h.prefers(A), h.prefers(B), h.prefers(C)), (40, 40, 40))
}

/// The order counts the group's own preferred member too, as the table
/// stands just before the record: a group whose hint names B orders B
/// after A and C, and keeps it.
fn the_order_counts_the_groups_own_preferred_member() -> Result<(), String> {
    let mut h = founded(2)?;
    apply(&mut h, 2, &hint(1, 0, B))?;
    apply(&mut h, 3, &first_placement(1, 0, &[B, C, A]))?;
    same("the placement", rec(&h, 1)?.placement, &[A, C, B][..])?;
    same("the preferred member", rec(&h, 1)?.preferred, B)
}

/// `handback.5`: a lead hint that came before the first placement is kept,
/// when the placement names its machine.
fn a_lead_hint_before_the_first_placement_is_kept() -> Result<(), String> {
    let mut h = founded(3)?;
    apply(&mut h, 2, &hint(1, 0, C))?;
    apply(&mut h, 3, &first_placement(1, 0, &[A, B, C]))?;
    same("the preferred member", rec(&h, 1)?.preferred, C)?;
    same("groups that prefer A and C", (h.prefers(A), h.prefers(C)), (0, 1))
}

/// `handback.6`: a hint whose machine the first placement leaves out has
/// left the placement, so the placement's first is picked.
fn a_hint_the_placement_leaves_out_is_picked_again() -> Result<(), String> {
    let mut h = founded(2)?;
    apply(&mut h, 2, &hint(1, 0, D))?;
    apply(&mut h, 3, &first_placement(1, 0, &[C, B, A]))?;
    same("the preferred member", rec(&h, 1)?.preferred, A)?;
    same("groups that prefer A and D", (h.prefers(A), h.prefers(D)), (1, 0))
}

/// A second proposal of a first placement, as an ask sent again, changes
/// nothing: not the order, not the pick.
fn a_second_proposal_changes_nothing() -> Result<(), String> {
    let mut h = founded(3)?;
    apply(&mut h, 2, &first_placement(1, 0, &[A, B, C]))?;
    let before = h.clone();
    same("the second", apply(&mut h, 3, &first_placement(1, 0, &[C, B, A]))?, Applied::Nothing)?;
    same("the record", rec(&h, 1)?, rec(&before, 1)?)?;
    same("the placement", rec(&h, 1)?.placement, &[A, B, C][..])?;
    same("groups that prefer A", h.prefers(A), 1)
}

/// The founding model's `line:home-first`: a first placement is taken only
/// while the record holds none. A later one changes nothing, even when it
/// names more machines than the first: taken, it would order the placement
/// again after the group took the first into its log.
fn a_first_placement_is_taken_once() -> Result<(), String> {
    let mut h = founded(3)?;
    // With two machines listed, a first placement of both.
    apply(&mut h, 2, &first_placement(1, 0, &[B, A]))?;
    same("the first", rec(&h, 1)?.placement, &[A, B][..])?;
    hold(rec(&h, 1)?.placed, "the record marked placed")?;
    let before = h.clone();
    same("a longer second", apply(&mut h, 3, &first_placement(1, 0, &[C, B, A]))?, Applied::Nothing)?;
    same("the placement", rec(&h, 1)?.placement, &[A, B][..])?;
    same("the record", rec(&h, 1)?, rec(&before, 1)?)
}

/// A first placement that comes after an update whose placement names more
/// machines changes nothing.
fn a_first_placement_after_a_longer_update_changes_nothing() -> Result<(), String> {
    let mut h = founded(2)?;
    apply(&mut h, 2, &first_placement(1, 0, &[A, B, C]))?;
    apply(&mut h, 3, &update(1, 0, &[A, B, C], &[D], A, &[A, B, C, D], 9))?;
    same("a late first placement", apply(&mut h, 4, &first_placement(1, 0, &[D, C, B]))?, Applied::Nothing)?;
    same("the placement", rec(&h, 1)?.placement, &[A, B, C, D][..])
}

/// With two machines listed, a first placement of both is taken and picks.
fn a_first_placement_of_every_listed_machine_picks() -> Result<(), String> {
    let mut h = founded(2)?;
    apply(&mut h, 2, &first_placement(1, 0, &[B, A]))?;
    same("the placement", rec(&h, 1)?.placement, &[A, B][..])?;
    same("the preferred member", rec(&h, 1)?.preferred, A)
}

/// A first placement that names no more machines than founding's, the
/// founder alone, changes nothing: no pick at one machine.
fn a_placement_no_longer_than_the_founders_changes_nothing() -> Result<(), String> {
    let mut h = founded(2)?;
    same("a placement of the founder", apply(&mut h, 2, &first_placement(1, 0, &[A]))?, Applied::Nothing)?;
    same("another of one machine", apply(&mut h, 2, &first_placement(1, 0, &[B]))?, Applied::Nothing)?;
    same("the preferred member", rec(&h, 1)?.preferred, 0)
}

/// Each peer's count of preferred groups follows every pick, hint and
/// pick again: a machine that stops being a group's preferred member
/// stops counting it.
fn the_counts_follow_each_pick() -> Result<(), String> {
    let mut h = founded(4)?;
    apply(&mut h, 2, &first_placement(1, 0, &[A, B, C]))?;
    apply(&mut h, 2, &first_placement(2, 0, &[A, B, C]))?;
    same("after two picks", (h.prefers(A), h.prefers(B)), (1, 1))?;
    apply(&mut h, 3, &hint(1, 0, C))?;
    same("after a hint", (h.prefers(A), h.prefers(B), h.prefers(C)), (0, 1, 1))?;
    apply(&mut h, 4, &update(2, 0, &[A, C, D], &[], A, &[D, C, A], 7))?;
    same("after a pick again", (h.prefers(B), h.prefers(D)), (0, 1))?;
    // The next first placement reads those counts: A and B are preferred
    // by none, so A first.
    apply(&mut h, 5, &first_placement(3, 0, &[C, D, B, A]))?;
    same("the next order", rec(&h, 3)?.placement, &[A, B, C, D][..])
}

/// `meta-directory.1`: an update whose `at` is above the record's makes
/// the record its group's committed config and leader, and takes its
/// placement.
fn an_update_makes_the_record_its_groups_config() -> Result<(), String> {
    let mut h = founded(2)?;
    apply(&mut h, 2, &update(1, 0, &[A, B, C], &[D], B, &[A, B, C, D], 5))?;
    let r = rec(&h, 1)?;
    same("voters", r.voters, &[A, B, C][..])?;
    same("learners", r.learners, &[D][..])?;
    same("leader", r.leader, B)?;
    same("placement", r.placement, &[A, B, C, D][..])?;
    same("at", r.at, 5)?;
    apply(&mut h, 3, &update(1, 0, &[B, C, D], &[], C, &[B, C, D, A], 8))?;
    let r = rec(&h, 1)?;
    same("voters after", r.voters, &[B, C, D][..])?;
    same("learners after", r.learners, &[][..])?;
    same("leader after", r.leader, C)?;
    same("placement after", r.placement, &[B, C, D, A][..])?;
    same("at after", r.at, 8)
}

/// A late update, its `at` below the record's, and a doubled one, its
/// `at` the record's, change nothing.
fn a_late_or_doubled_update_changes_nothing() -> Result<(), String> {
    let mut h = founded(2)?;
    apply(&mut h, 2, &update(1, 0, &[A, B, C], &[], A, &[A, B, C], 5))?;
    let before = h.clone();
    same("a late update", apply(&mut h, 3, &update(1, 0, &[A], &[B], A, &[A, B, C, D, E], 4))?, Applied::Nothing)?;
    same("a doubled update", apply(&mut h, 3, &update(1, 0, &[A, B], &[], B, &[A, B, C, D], 5))?, Applied::Nothing)?;
    same("the record", rec(&h, 1)?, rec(&before, 1)?)
}

/// An update whose placement names fewer machines than the record's takes
/// its config, leader and `at`, and leaves the placement.
fn an_update_with_a_shorter_placement_takes_its_config_alone() -> Result<(), String> {
    let mut h = founded(2)?;
    apply(&mut h, 2, &update(1, 0, &[A, B, C], &[D], A, &[A, B, C, D], 5))?;
    let m = apply(&mut h, 3, &update(1, 0, &[A, B, D], &[], D, &[A, B, D], 6))?;
    same("what moved", m, Applied::Group { group: 1, moved: moved::CONFIG | moved::LEADER | moved::AT })?;
    let r = rec(&h, 1)?;
    same("voters", r.voters, &[A, B, D][..])?;
    same("leader", r.leader, D)?;
    same("at", r.at, 6)?;
    same("placement", r.placement, &[A, B, C, D][..])
}

/// `handback.5`: an update carries no preferred member, so a lead hint
/// stays.
fn an_update_never_undoes_a_lead_hint() -> Result<(), String> {
    let mut h = founded(2)?;
    apply(&mut h, 2, &first_placement(1, 0, &[A, B, C]))?;
    apply(&mut h, 3, &hint(1, 0, C))?;
    apply(&mut h, 4, &update(1, 0, &[A, B, C], &[], A, &[A, B, C], 6))?;
    same("the preferred member", rec(&h, 1)?.preferred, C)
}

/// `handback.5`: an update whose placement still names the preferred
/// member keeps it, wherever it stands.
fn an_update_whose_placement_keeps_the_preferred_member_keeps_it() -> Result<(), String> {
    let mut h = founded(2)?;
    apply(&mut h, 2, &first_placement(1, 0, &[A, B, C]))?;
    apply(&mut h, 3, &update(1, 0, &[A, B, C], &[D], B, &[B, C, D, A], 6))?;
    same("the preferred member", rec(&h, 1)?.preferred, A)?;
    same("groups that prefer A and B", (h.prefers(A), h.prefers(B)), (1, 0))
}

/// `handback.5` and `.6`: an update whose placement leaves out the
/// preferred member, which has so left the stored placement, picks again:
/// the placement's first machine, in its own order.
fn an_update_whose_placement_drops_the_preferred_member_picks_its_first() -> Result<(), String> {
    let mut h = founded(2)?;
    apply(&mut h, 2, &first_placement(1, 0, &[A, B, C]))?;
    let m = apply(&mut h, 3, &update(1, 0, &[B, C, D], &[], C, &[D, B, C], 6))?;
    hold(matches!(m, Applied::Group { moved, .. } if moved & moved::PREFERRED != 0), "the preferred member moved")?;
    same("the preferred member", rec(&h, 1)?.preferred, D)?;
    same("groups that prefer A and D", (h.prefers(A), h.prefers(D)), (0, 1))
}

/// A pick that has not happened is not made by an update: a record with
/// no preferred member gets none from one.
fn an_update_makes_no_first_pick() -> Result<(), String> {
    let mut h = founded(2)?;
    apply(&mut h, 2, &update(1, 0, &[A], &[B, C], A, &[A, B, C], 4))?;
    same("the preferred member", rec(&h, 1)?.preferred, 0)?;
    same("the placement", rec(&h, 1)?.placement, &[A, B, C][..])
}

/// An update of a higher incarnation is taken whole, whatever its `at` and
/// its placement's length; it picks again when its placement leaves the
/// preferred member out.
fn an_update_of_a_higher_incarnation_is_taken_whole() -> Result<(), String> {
    let mut h = founded(2)?;
    apply(&mut h, 2, &first_placement(1, 0, &[A, B, C]))?;
    apply(&mut h, 3, &update(1, 0, &[A, B, C], &[D], A, &[A, B, C, D], 9))?;
    let m = apply(&mut h, 4, &update(1, 1, &[B, C], &[], B, &[B, C], 3))?;
    hold(matches!(m, Applied::Group { moved, .. } if moved & moved::INCARNATION != 0), "the incarnation moved")?;
    let r = rec(&h, 1)?;
    same("incarnation", r.incarnation, 1)?;
    same("voters", r.voters, &[B, C][..])?;
    same("learners", r.learners, &[][..])?;
    same("placement", r.placement, &[B, C][..])?;
    same("at", r.at, 3)?;
    same("preferred member", r.preferred, B)?;
    same("the incarnation by lookup", h.incarnation(1), Some(1))
}

/// An entry of a lower incarnation than the record's changes nothing,
/// whatever its kind.
fn an_entry_of_a_lower_incarnation_changes_nothing() -> Result<(), String> {
    let mut h = founded(2)?;
    apply(&mut h, 2, &update(1, 2, &[A, B, C], &[], A, &[A, B, C], 5))?;
    let before = h.clone();
    same("a first placement", apply(&mut h, 3, &first_placement(1, 1, &[A, B, C, D]))?, Applied::Nothing)?;
    same("an update", apply(&mut h, 3, &update(1, 1, &[D], &[], D, &[D, E, A, B], 50))?, Applied::Nothing)?;
    same("a hint", apply(&mut h, 3, &hint(1, 0, E))?, Applied::Nothing)?;
    same("the record", rec(&h, 1)?, rec(&before, 1)?)
}

/// Only an update raises the incarnation: a hint or a first placement of a
/// higher one is taken, and the incarnation stays.
fn only_an_update_raises_the_incarnation() -> Result<(), String> {
    let mut h = founded(3)?;
    apply(&mut h, 2, &hint(1, 3, C))?;
    same("group 1's preferred member", rec(&h, 1)?.preferred, C)?;
    same("group 1's incarnation", h.incarnation(1), Some(0))?;
    apply(&mut h, 3, &first_placement(2, 3, &[A, B, C]))?;
    same("group 2's preferred member", rec(&h, 2)?.preferred, A)?;
    same("group 2's incarnation", h.incarnation(2), Some(0))
}

/// A lead hint sets the preferred member, whatever the placement; the
/// same hint again changes nothing.
fn a_lead_hint_sets_the_preferred_member() -> Result<(), String> {
    let mut h = founded(2)?;
    apply(&mut h, 2, &first_placement(1, 0, &[A, B, C]))?;
    apply(&mut h, 3, &hint(1, 0, E))?;
    same("the preferred member", h.preferred(1), E)?;
    same("groups that prefer A and E", (h.prefers(A), h.prefers(E)), (0, 1))?;
    same("again", apply(&mut h, 4, &hint(1, 0, E))?, Applied::Nothing)?;
    same("groups that prefer E", h.prefers(E), 1)
}

/// `handback.5`: a lead hint that names a machine outside the placement is
/// never undone by a later update, since the member was never in the
/// stored placement and so has not left it. Once a placement names it and
/// a later one leaves it out, it has left, and the apply picks again.
fn an_update_keeps_a_hint_outside_the_placement() -> Result<(), String> {
    let mut h = founded(2)?;
    apply(&mut h, 2, &first_placement(1, 0, &[A, B, C]))?;
    apply(&mut h, 3, &hint(1, 0, E))?;
    let m = apply(&mut h, 4, &update(1, 0, &[A, B, C], &[], A, &[C, B, A], 6))?;
    same("what moved", m, Applied::Group { group: 1, moved: moved::CONFIG | moved::PLACEMENT | moved::AT })?;
    same("the preferred member", rec(&h, 1)?.preferred, E)?;
    same("groups that prefer C and E", (h.prefers(C), h.prefers(E)), (0, 1))?;
    apply(&mut h, 5, &update(1, 0, &[A, B, E], &[], A, &[E, B, A], 8))?;
    same("named by the placement", rec(&h, 1)?.preferred, E)?;
    let m = apply(&mut h, 6, &update(1, 0, &[A, B, C], &[], A, &[B, C, A], 10))?;
    hold(matches!(m, Applied::Group { moved, .. } if moved & moved::PREFERRED != 0), "the preferred member moved")?;
    same("left the placement: picked again", rec(&h, 1)?.preferred, B)?;
    same("groups that prefer B and E", (h.prefers(B), h.prefers(E)), (1, 0))
}

/// `meta-directory.4`: a removed copy may delete its files only once the
/// group's record shows the config without it; never for a group with no
/// record.
fn a_removed_copy_may_delete_once_the_record_leaves_it_out() -> Result<(), String> {
    let mut h = founded(2)?;
    apply(&mut h, 2, &update(1, 0, &[A, B, C], &[D], A, &[A, B, C, D], 5))?;
    // Each copy joined at or before the update at 5.
    same("D, a learner", h.without(1, D, (0, 5)), false)?;
    same("C, a voter", h.without(1, C, (0, 5)), false)?;
    apply(&mut h, 3, &update(1, 0, &[A, B, D], &[], A, &[A, B, D], 6))?;
    same("C, removed", h.without(1, C, (0, 5)), true)?;
    same("D, now a voter", h.without(1, D, (0, 5)), false)?;
    same("a group with no record", h.without(7, C, (0, 0)), false)
}

/// `meta-directory.4`: a copy added after the record's `at` is not named
/// by the record yet, and is not removed. The lookup says yes only once
/// the record reflects the config entry that last made the copy a member,
/// or a later one: its `at` at or above that entry's index, within an
/// incarnation, or a record of a higher incarnation, whose `at` may be
/// lower after a recover.
fn a_copy_added_after_the_records_at_is_not_removed() -> Result<(), String> {
    let mut h = founded(2)?;
    apply(&mut h, 2, &update(1, 0, &[A, B, C], &[], A, &[A, B, C], 5))?;
    // E is added as a learner at the group's index 7; the record is at 5.
    same("E, added at 7, the record at 5", h.without(1, E, (0, 7)), false)?;
    apply(&mut h, 3, &update(1, 0, &[A, B, C], &[E], A, &[A, B, C, E], 7))?;
    same("E, named at 7", h.without(1, E, (0, 7)), false)?;
    // E is taken out at 9: once the record reflects 9, it may delete.
    apply(&mut h, 4, &update(1, 0, &[A, B, C], &[], A, &[A, B, C], 9))?;
    same("E, taken out at 9", h.without(1, E, (0, 7)), true)?;
    // E added again at 12 is not removed by the record at 9.
    same("E, added again at 12, the record at 9", h.without(1, E, (0, 12)), false)?;
    // A recover: the record of incarnation 1 is past every entry of
    // incarnation 0, though its `at` is lower.
    apply(&mut h, 5, &update(1, 1, &[A, B], &[], A, &[A, B], 3))?;
    same("E, added at 12 of incarnation 0, the record at 3 of 1", h.without(1, E, (0, 12)), true)?;
    same("E, added at 4 of incarnation 1, the record at 3", h.without(1, E, (1, 4)), false)
}

/// The members record is the whole table each time: the second replaces
/// the first, a removed member stays marked gone, and one it no longer
/// names is not kept.
fn the_members_record_is_taken_whole_each_time() -> Result<(), String> {
    let mut h = Home::new();
    apply(&mut h, FIRST, &members(&[(A, "a:1", false), (B, "b:1", false), (C, "c:1", false)]))?;
    apply(&mut h, 2, &members(&[(A, "a:2", false), (B, "b:1", true), (D, "d:1", false)]))?;
    let got: Vec<(u64, &str, bool)> = h.members().iter().map(|m| (m.peer, m.address.as_str(), m.gone)).collect();
    same("the members", got, vec![(A, "a:2", false), (B, "b:1", true), (D, "d:1", false)])?;
    same("B marked gone", h.member(B).map(|m| m.gone), Some(true))?;
    hold(h.member(C).is_none(), "C no longer named")?;
    same("D's name", h.member(D).map(|m| m.name), Some(name_of(D)))?;
    let again = h.members_record().ok_or("no members record kept")?;
    same(
        "the record read again",
        again.iter().map(|m| (m.peer, m.gone)).collect::<Vec<_>>(),
        vec![(A, false), (B, true), (D, false)],
    )?;
    // A shorter third: the rows past its count are let go.
    apply(&mut h, 3, &members(&[(A, "a:3", false), (D, "d:1", false)]))?;
    let got: Vec<(u64, &str, bool)> = h.members().iter().map(|m| (m.peer, m.address.as_str(), m.gone)).collect();
    same("the members after a shorter record", got, vec![(A, "a:3", false), (D, "d:1", false)])?;
    hold(h.member(B).is_none(), "B no longer named")
}

/// The members record the table keeps is what Node hands to a thread's
/// table of machines (`Machines::members`): each member made a row, a gone
/// one marked removed.
fn the_members_record_feeds_a_table_of_machines() -> Result<(), String> {
    let mut h = Home::new();
    let ids = |k: u8| Who { name: [k; 16], disk: [k + 100; 16] };
    let peer = |w: Who| kernel::members::peer_id(&w.disk);
    let (b, c) = (ids(2), ids(3));
    let mut list = vec![
        Member { peer: peer(b), name: b.name, disk: b.disk, address: "b:1", gone: false },
        Member { peer: peer(c), name: c.name, disk: c.disk, address: "c:1", gone: true },
    ];
    list.sort_by_key(|m| m.peer);
    let mut body = Vec::new();
    put_members(&mut body, &list);
    apply(&mut h, FIRST, &record(&body))?;
    let mut t = Machines::new(&Opts { me: ids(1), address: "a:1", hosts: &[], evict_ms: 600_000, dial_ms: 1_000 });
    let (mut roll, mut fx) = (Roll::new(), Fx::new());
    let refused = t.members(&h.members_record().ok_or("no members record kept")?, &mut roll, 7, &mut fx);
    same("refused", refused, 0)?;
    same("rows", t.count(), 3)?;
    same("C removed", roll.get(peer(c)).map(|m| m.removed), Some(true))?;
    same("B a member", roll.get(peer(b)).map(|m| m.removed), Some(false))
}

/// The slot table gives each slot its group; with no runs, every slot is
/// the home group's.
fn the_slot_table_gives_each_slot_its_group() -> Result<(), String> {
    let mut h = Home::new();
    same("before any", (h.group_of(0), h.group_of(4_095)), (0, 0))?;
    apply(&mut h, FIRST, &slots(&[(0, 1_000, 0), (1_000, 24, 2), (1_024, 3_072, 1)]))?;
    let at = [(0, 0), (999, 0), (1_000, 2), (1_023, 2), (1_024, 1), (4_095, 1)];
    for (slot, group) in at {
        same(&format!("slot {slot}"), h.group_of(slot), group)?;
    }
    same("runs", h.runs().len(), 3)?;
    apply(&mut h, 2, &slots(&[]))?;
    same("runs after none", h.runs().len(), 0)?;
    same("slot 4,095 after none", h.group_of(4_095), 0)?;
    // At 16 runs or fewer the runs are searched, above it each slot is
    // listed: both give every slot its group, one way after the other.
    for (k, groups) in [17u16, 2, 16, 1_000, 1, 300].into_iter().enumerate() {
        apply(&mut h, 3 + u64::try_from(k).unwrap(), &even_slots(groups))?;
        let share = 4_096 / u32::from(groups);
        for slot in 0..4_096u16 {
            let want = u16::try_from((u32::from(slot) / share).min(u32::from(groups) - 1)).unwrap();
            same(&format!("{groups} groups, slot {slot}"), h.group_of(slot), want)?;
        }
    }
    Ok(())
}

/// The settings and the version are the latest written.
fn the_settings_and_the_version_are_the_latest_written() -> Result<(), String> {
    let mut h = Home::new();
    hold(h.settings().is_none(), "no settings before one")?;
    apply(&mut h, FIRST, &settings(1, 7, None))?;
    apply(&mut h, FIRST, &version(1))?;
    apply(&mut h, 2, &settings(2, 8, Some("a roll")))?;
    apply(&mut h, 3, &version(2))?;
    let s = h.settings().ok_or("no settings")?;
    same("version", s.version, 2)?;
    same("hashes", s.hashes.as_slice(), &[8; 16][..])?;
    same("options", s.options.as_slice(), &[wire::value::OBJECT, 0][..])?;
    same("gate", (s.read_only, s.reason.as_str()), (true, "a roll"))?;
    same("the version", h.version(), 2)?;
    apply(&mut h, 4, &settings(3, 8, None))?;
    let s = h.settings().ok_or("no settings")?;
    same("gate open again", (s.read_only, s.reason.as_str()), (false, ""))
}

/// A recover in the home log raises the home group's incarnation in its
/// record, when above it; a recover of another group is no home record.
fn a_recover_of_the_home_group_raises_its_incarnation() -> Result<(), String> {
    let mut h = founded(2)?;
    let m = apply(&mut h, 2, &recover(0, 3, &[A]))?;
    same("what moved", m, Applied::Group { group: 0, moved: moved::INCARNATION })?;
    same("group 0's incarnation", h.incarnation(0), Some(3))?;
    same("a lower one", apply(&mut h, 3, &recover(0, 2, &[A]))?, Applied::Nothing)?;
    same("still", h.incarnation(0), Some(3))?;
    same("another group's", apply(&mut h, 3, &recover(1, 5, &[A]))?, Applied::Other)?;
    same("group 1's incarnation", h.incarnation(1), Some(0))
}

/// A group's own records: each kept with the index of its entry, the
/// latest of each kind; a recover of another group and a home record are
/// not its own.
fn a_groups_own_records_keep_the_latest_with_their_index() -> Result<(), String> {
    let mut o = Own::new(2);
    same("a placement", own(&mut o, 3, &placement(&[C, A, B]))?, Applied::Placement)?;
    same("placement", (o.placement(), o.placed()), (&[C, A, B][..], 3))?;
    same("settings taken", own(&mut o, 4, &settings_taken(5))?, Applied::SettingsTaken)?;
    same("version taken", own(&mut o, 5, &version_taken(2))?, Applied::VersionTaken)?;
    same("fold", own(&mut o, 6, &fold(4, 1))?, Applied::Fold)?;
    same("recover", own(&mut o, 7, &recover(2, 1, &[A, C]))?, Applied::Recover)?;
    same("another group's recover", own(&mut o, 8, &recover(1, 4, &[B]))?, Applied::Other)?;
    same("a home record", own(&mut o, 8, &hint(2, 0, B))?, Applied::Other)?;
    same("settings", o.settings(), Some((5, 4)))?;
    same("version", o.version(), Some((2, 5)))?;
    same("fold", o.fold().map(|f| (f.schedule, f.fold, f.index)), Some((4, 1, 6)))?;
    same("incarnation and kept", (o.incarnation(), o.kept()), (1, &[A, C][..]))?;
    own(&mut o, 9, &placement(&[C, A, B, D]))?;
    own(&mut o, 10, &fold(5, 1))?;
    same("placement after", (o.placement(), o.placed()), (&[C, A, B, D][..], 9))?;
    same("fold after", o.fold().map(|f| (f.schedule, f.index)), Some((5, 10)))?;
    // A second, higher recover keeps its own copies alone.
    same("a higher recover", own(&mut o, 11, &recover(2, 3, &[B]))?, Applied::Recover)?;
    same("incarnation and kept after", (o.incarnation(), o.kept()), (3, &[B][..]))?;
    same("a lower recover", own(&mut o, 12, &recover(2, 2, &[A]))?, Applied::Nothing)?;
    same("kept after a lower", o.kept(), &[B][..])
}

/// A drop is kept step by step, each once however often it is written, and
/// group 1's line in its own log alone; the home log's is not its group's.
fn a_drop_is_kept_step_by_step() -> Result<(), String> {
    let mut h = founded(3)?;
    same("none asked", h.dropping(), None)?;
    for (at, step) in [(2, Closed), (3, Told(2)), (4, Told(1)), (5, Told(2)), (6, Closed)] {
        same("what moved", apply(&mut h, at, &drop_step(step))?, Applied::Drop)?;
        again(&h)?;
    }
    same("the groups told of", h.dropping(), Some(&Dropping { told: vec![1, 2], gone: false }))?;
    apply(&mut h, 7, &drop_step(Gone))?;
    same("gone", h.dropping().map(|d| d.gone), Some(true))?;
    again(&h)?;
    let (mut home, mut o) = (Own::new(0), Own::new(1));
    same("the home log's line", own(&mut home, 2, &drop_step(Closed))?, Applied::Other)?;
    same("a group's own", own(&mut o, 9, &drop_step(Closed))?, Applied::Drop)?;
    same("closed", (home.closed(), o.closed()), (false, true))
}

/// The home log is also the home group's own: fed to both tables, each
/// keeps what is its own.
fn the_home_groups_records_feed_both_tables() -> Result<(), String> {
    let (mut h, mut o) = (Home::new(), Own::new(0));
    let mut entry = first_entry(2);
    entry.push(placement(&[A]));
    entry.push(fold(4, 1));
    for r in &entry {
        apply(&mut h, FIRST, r)?;
        own(&mut o, FIRST, r)?;
    }
    same("the home group's placement", o.placement(), &[A][..])?;
    same("its fold", o.fold().map(|f| f.index), Some(FIRST))?;
    same("the home group's record", rec(&h, 0)?.placement, &[A][..])?;
    same("group 1's record", rec(&h, 1)?.voters, &[A][..])
}

/// A record that does not read is refused, a byte past it too, and
/// nothing changes.
fn a_record_that_does_not_read_changes_nothing() -> Result<(), String> {
    let mut h = founded(2)?;
    let before = h.clone();
    let mut bad = hint(1, 0, B);
    let at = bad.len() - 9;
    bad[at] = 9; // the kind byte: 9 names no kind
    hold(h.apply(2, &bad).is_err(), "a group record of kind 9 refused")?;
    let mut long = hint(1, 0, B);
    long.push(0);
    same("a byte past it", h.apply(2, &long), Err(Refused::Trailing))?;
    hold(h.apply(2, &[]).is_err(), "no bytes refused")?;
    same("the table", h == before, true)?;
    let mut o = Own::new(1);
    same("a byte past one's own", o.apply(2, &[placement(&[A]), vec![0]].concat()), Err(Refused::Trailing))
}

/// A save holds the records in force (SHAPES 9, "Table 9"): a new table
/// fed them equals the one that gave them, the first index with it.
fn again(h: &Home) -> Result<(), String> {
    let (mut list, mut n) = (Vec::new(), Home::new());
    h.records(&mut list);
    hold(list.windows(2).all(|w| w[0].0 <= w[1].0), "the indexes rise")?;
    for (index, r) in &list {
        apply(&mut n, *index, r)?;
    }
    same("the table made again", &n, h)
}

/// The same of a group's own records, and of tables that hold none.
fn the_records_in_force_make_the_tables_again() -> Result<(), String> {
    again(&Home::new())?;
    let mut h = founded(3)?;
    again(&h)?;
    apply(&mut h, 2, &first_placement(1, 0, &[B, A, C]))?;
    apply(&mut h, 3, &update(2, 1, &[A, B], &[C], B, &[A, B, C], 9))?;
    apply(&mut h, 4, &recover(0, 2, &[A]))?;
    again(&h)?;
    let mut o = Own::new(1);
    let mut said = |index, r: Vec<u8>| -> Result<(), String> {
        own(&mut o, index, &r)?;
        let (mut list, mut n) = (Vec::new(), Own::new(1));
        o.records(&mut list);
        for (index, r) in &list {
            own(&mut n, *index, r)?;
        }
        same("the group's own made again", &n, &o)
    };
    said(3, placement(&[C, A]))?;
    said(4, settings_taken(7))?;
    said(5, version_taken(2))?;
    said(6, fold(4, 1))?;
    said(7, recover(1, 2, &[A, C]))?;
    said(8, placement(&[A, B, C]))?;
    said(9, drop_step(Closed))?;
    said(10, drop_step(Closed))
}

/// A long seeded run of group records of every kind, of groups with and
/// without records, of lower, equal and higher incarnations, late and
/// doubled, a few to an entry: after each, every record, preferred member,
/// incarnation and count is the page's model's.
fn the_table_follows_the_pages_model() -> Result<(), String> {
    for seed in [1, 2, 3] {
        let mut h = Home::new();
        let mut m = Model::default();
        let mut d = Draw(seed);
        for r in first_entry(8) {
            apply(&mut h, FIRST, &r)?;
        }
        m.other(FIRST);
        for g in 0..8 {
            m.group(
                FIRST,
                &Said {
                    group: g,
                    kind: GroupKind::Founding,
                    incarnation: 0,
                    voters: vec![A],
                    learners: vec![],
                    leader: A,
                    placement: vec![A],
                    preferred: 0,
                    at: 0,
                },
            );
        }
        m.check(&h)?;
        let mut index = FIRST;
        for step in 0..3_000 {
            index += d.below(2);
            let s = d.said();
            apply(&mut h, index, &s.bytes())?;
            m.group(index, &s);
            m.check(&h).map_err(|e| format!("seed {seed}, step {step}, after {s:?}: {e}"))?;
        }
        again(&h)?;
    }
    Ok(())
}

/// The counts of preferred members are derived: a peer whose count fell to
/// 0 stays in the list, so a pick back and forth makes no heap call, and
/// the table's equality reads it as no count. So a copy whose counts were
/// rebuilt from the records, as a snapshot's load will, equals one fed the
/// log.
fn a_count_at_zero_is_no_count() -> Result<(), String> {
    let mut fed = founded(2)?;
    apply(&mut fed, 2, &hint(1, 0, C))?;
    apply(&mut fed, 3, &hint(1, 0, D))?;
    same("groups that prefer C and D", (fed.prefers(C), fed.prefers(D)), (0, 1))?;
    let mut rebuilt = founded(2)?;
    apply(&mut rebuilt, 3, &hint(1, 0, D))?;
    hold(fed == rebuilt, "the copy fed the log equals the one with no count of C")?;
    apply(&mut rebuilt, 3, &hint(0, 0, D))?;
    hold(fed != rebuilt, "a record that differs still differs")
}

/// Every copy keeps the home records alike (`home-records.1`): two tables
/// fed one log, one record at a time, hold the same table at every step,
/// and it is not empty.
fn two_copies_fed_one_log_hold_one_table() -> Result<(), String> {
    let mut d = Draw(99);
    let mut log: Vec<(u64, Vec<u8>)> = first_entry(8).into_iter().map(|r| (FIRST, r)).collect();
    let mut index = FIRST;
    for k in 0..2_000u64 {
        index += d.below(2);
        let r = match k % 50 {
            0 => members(&[(A, "a:1", false), (B, "b:1", k % 100 == 0), (C, "c:1", false)]),
            25 => settings(k, 1, None),
            _ => d.said().bytes(),
        };
        log.push((index, r));
    }
    let (mut one, mut two) = (Home::new(), Home::new());
    for (step, (i, r)) in log.iter().enumerate() {
        let a = apply(&mut one, *i, r)?;
        let b = apply(&mut two, *i, r)?;
        same(&format!("step {step}: what moved"), a, b)?;
        if one != two {
            return Err(format!("step {step}: the two tables differ"));
        }
    }
    hold(one.groups().count() >= 8, "both hold eight groups' records or more")?;
    hold(one.members().len() == 3, "both hold the members")?;
    hold((1..8).any(|g| one.preferred(g) != 0), "a pick was made")
}
