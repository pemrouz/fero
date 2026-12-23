//! The versions' table: the gate, the raises, the take-up and the checks
//! at a join and an open (HEAL 2.14, "As built in the kernel").

use kernel::home::{Home, Own};
use kernel::version::{
    self, alter, check, fold_due, fold_raise, open, raise, take, Build, Differs, Gate, Held, Raise, Take, Unfit,
    READ_ONLY, RETRY,
};

use super::{
    all_say, both, build, fold, held_settings, hold, row_of, same, settings, settings_taken, version, version_taken,
    Row, NEW, OPTIONS,
};
use crate::heals::{healthy, peer, peers, updated, Built, Got, St, A, B, C, D, HASH, NOW, UP, W};

pub const ROWS: &[(&str, Row)] = &[
    ("a_build_speaks_its_range_and_version_0", a_build_speaks_its_range_and_version_0),
    (
        "a_machine_speaks_only_what_its_hello_said_since_its_link_opened",
        a_machine_speaks_only_what_its_hello_said_since_its_link_opened,
    ),
    ("a_raise_waits_for_every_copy_to_say_it_speaks_it", a_raise_waits_for_every_copy_to_say_it_speaks_it),
    ("a_raise_names_the_copy_it_waits_on", a_raise_names_the_copy_it_waits_on),
    ("a_copy_that_is_down_holds_a_raise", a_copy_that_is_down_holds_a_raise),
    ("a_learner_holds_a_raise_too", a_learner_holds_a_raise_too),
    ("a_raise_is_never_at_or_below_the_tables_version", a_raise_is_never_at_or_below_the_tables_version),
    ("the_home_table_takes_no_version_below_its_own", the_home_table_takes_no_version_below_its_own),
    ("a_group_takes_up_no_version_below_its_own", a_group_takes_up_no_version_below_its_own),
    ("a_group_takes_up_no_settings_below_its_own", a_group_takes_up_no_settings_below_its_own),
    ("a_fold_raise_waits_for_every_copy_of_the_group", a_fold_raise_waits_for_every_copy_of_the_group),
    ("a_learner_holds_a_fold_raise", a_learner_holds_a_fold_raise),
    (
        "a_log_that_names_no_fold_gets_the_highest_every_copy_runs",
        a_log_that_names_no_fold_gets_the_highest_every_copy_runs,
    ),
    ("a_log_that_names_a_fold_gets_none", a_log_that_names_a_fold_gets_none),
    ("a_learner_is_counted_for_the_first_fold", a_learner_is_counted_for_the_first_fold),
    ("a_group_takes_up_the_settings_the_home_table_holds", a_group_takes_up_the_settings_the_home_table_holds),
    ("a_group_takes_up_nothing_it_has", a_group_takes_up_nothing_it_has),
    ("a_take_up_waits_for_every_copy_of_the_groups_config", a_take_up_waits_for_every_copy_of_the_groups_config),
    ("the_home_group_takes_nothing_up", the_home_group_takes_nothing_up),
    (
        "a_raised_version_is_taken_up_only_under_a_leader_that_speaks_it",
        a_raised_version_is_taken_up_only_under_a_leader_that_speaks_it,
    ),
    ("every_write_is_refused_while_the_gate_is_read_only", every_write_is_refused_while_the_gate_is_read_only),
    ("an_open_gate_judges_every_write", an_open_gate_judges_every_write),
    ("the_gate_opens_again_with_the_settings", the_gate_opens_again_with_the_settings),
    ("a_table_behind_the_groups_take_up_waits", a_table_behind_the_groups_take_up_waits),
    ("a_table_behind_the_groups_version_take_up_waits", a_table_behind_the_groups_version_take_up_waits),
    ("a_settings_take_up_held_and_not_applied_holds_writes", a_settings_take_up_held_and_not_applied_holds_writes),
    (
        "a_copy_that_cannot_speak_its_groups_version_takes_no_write",
        a_copy_that_cannot_speak_its_groups_version_takes_no_write,
    ),
    ("a_copy_that_cannot_run_its_held_fold_does_not_stand", a_copy_that_cannot_run_its_held_fold_does_not_stand),
    (
        "a_copy_raised_past_its_build_in_the_home_table_does_not_stand",
        a_copy_raised_past_its_build_in_the_home_table_does_not_stand,
    ),
    ("the_version_in_force_is_the_groups_take_up", the_version_in_force_is_the_groups_take_up),
    ("a_copy_applies_only_under_a_fold_it_runs", a_copy_applies_only_under_a_fold_it_runs),
    ("the_fold_in_force_moves_at_its_entry", the_fold_in_force_moves_at_its_entry),
    (
        "a_machine_that_has_not_said_it_speaks_the_version_is_not_made_a_copy",
        a_machine_that_has_not_said_it_speaks_the_version_is_not_made_a_copy,
    ),
    ("a_join_reads_the_groups_take_up_where_the_table_lags", a_join_reads_the_groups_take_up_where_the_table_lags),
    (
        "the_resource_check_refuses_a_build_that_cannot_speak_the_version",
        the_resource_check_refuses_a_build_that_cannot_speak_the_version,
    ),
    (
        "an_open_with_the_records_options_and_an_allowed_hash_is_taken",
        an_open_with_the_records_options_and_an_allowed_hash_is_taken,
    ),
    ("an_open_with_other_options_is_refused", an_open_with_other_options_is_refused),
    ("an_open_whose_hash_is_not_allowed_is_refused", an_open_whose_hash_is_not_allowed_is_refused),
    (
        "an_open_with_other_options_is_taken_while_an_alter_allows_its_hash",
        an_open_with_other_options_is_taken_while_an_alter_allows_its_hash,
    ),
    (
        "a_returning_copy_opens_against_a_live_peers_newer_settings",
        a_returning_copy_opens_against_a_live_peers_newer_settings,
    ),
    ("an_older_peer_record_does_not_override_the_copys_own", an_older_peer_record_does_not_override_the_copys_own),
    ("an_alter_drops_no_hash_a_copy_still_runs_alone", an_alter_drops_no_hash_a_copy_still_runs_alone),
    ("drawn_runs_keep_the_pages_version_properties", super::world::drawn_runs_keep_the_pages_version_properties),
];

fn a_build_speaks_its_range_and_version_0() -> Result<(), String> {
    let b = Build::new(2, 3, &[(1, 1), (1, 2)]);
    hold(b.speaks(0) && b.speaks(2) && b.speaks(3), "a version in range not spoken")?;
    hold(!b.speaks(1) && !b.speaks(4), "a version out of range spoken")?;
    hold(b.runs((1, 2)) && !b.runs((1, 3)) && !b.runs((2, 1)), "the fold versions run")
}

fn a_machine_speaks_only_what_its_hello_said_since_its_link_opened() -> Result<(), String> {
    let mut b = healthy().build();
    let n = row_of(&b, B);
    hold(b.codes.speaks(n, 0), "version 0 not spoken")?;
    hold(!b.codes.speaks(n, 1), "a version spoken with nothing said")?;
    b.codes.spoke(n, 1, 2, &[(1, 1)]);
    hold(b.codes.speaks(n, 2) && !b.codes.speaks(n, 3), "the range said")?;
    hold(b.codes.folds(n, (1, 1)) && !b.codes.folds(n, (1, 2)), "the folds said")?;
    b.codes.down(n);
    hold(!b.codes.speaks(n, 2) && !b.codes.folds(n, (1, 1)), "a word kept past its link's close")?;
    hold(b.codes.speaks(n, 0), "version 0 not spoken once down")
}

fn raise_of(b: &Built, v: u8) -> bool {
    raise(v, &b.home, &b.machines, &b.codes).goes()
}

/// A raise that waits names the first copy that has not said it speaks
/// the version, so health can name it; one at or below the version in
/// force says so.
fn a_raise_names_the_copy_it_waits_on() -> Result<(), String> {
    let mut b = healthy().build();
    all_say(&mut b, &[A, B], 2, &[(1, 1)]);
    same("the answer", raise(2, &b.home, &b.machines, &b.codes), Raise::Waits(peer(C)))?;
    all_say(&mut b, &[C], 2, &[(1, 1)]);
    same("every copy speaks it", raise(2, &b.home, &b.machines, &b.codes), Raise::Goes)?;
    same("version 0", raise(0, &b.home, &b.machines, &b.codes), Raise::Low)
}

/// `cluster-version.2`: `C` has not said it speaks 2.
fn a_raise_waits_for_every_copy_to_say_it_speaks_it() -> Result<(), String> {
    let mut b = healthy().build();
    all_say(&mut b, &[A, B], 2, &[(1, 1)]);
    hold(!raise_of(&b, 2), "a raise past a copy that said nothing")?;
    all_say(&mut b, &[C], 1, &[(1, 1)]);
    hold(!raise_of(&b, 2), "a raise past a copy that speaks 1")?;
    all_say(&mut b, &[C], 2, &[(1, 1)]);
    hold(raise_of(&b, 2), "no raise once every copy speaks it")
}

/// The format model's `now`: a copy down may come back on old code.
fn a_copy_that_is_down_holds_a_raise() -> Result<(), String> {
    let mut b = healthy().build();
    all_say(&mut b, &[A, B, C], 2, &[(1, 1)]);
    let n = row_of(&b, C);
    b.codes.down(n);
    hold(!raise_of(&b, 2), "a raise with a copy down")
}

fn a_learner_holds_a_raise_too() -> Result<(), String> {
    let w = W {
        learners: vec![D],
        placement: vec![A, B, C, D],
        record: Some(updated(&[A, B, C], &[D], &[A, B, C, D], 10)),
        ..healthy()
    };
    let mut b = w.build();
    all_say(&mut b, &[A, B, C], 2, &[(1, 1)]);
    hold(!raise_of(&b, 2), "a raise past a learner that said nothing")?;
    all_say(&mut b, &[D], 2, &[(1, 1)]);
    hold(raise_of(&b, 2), "no raise once the learner speaks it")
}

/// `cluster-version.5`.
fn a_raise_is_never_at_or_below_the_tables_version() -> Result<(), String> {
    let mut b = healthy().build();
    all_say(&mut b, &[A, B, C], 3, &[(1, 1)]);
    b.home.apply(20, &version(2)).expect("a version record");
    hold(!raise_of(&b, 2) && !raise_of(&b, 1), "a raise to the version held or lower")?;
    hold(raise_of(&b, 3), "no raise above the version held")
}

/// `cluster-version.5` in `Home::apply`.
fn the_home_table_takes_no_version_below_its_own() -> Result<(), String> {
    let mut home = Home::new();
    home.apply(1, &version(3)).expect("a version record");
    home.apply(2, &version(2)).expect("a version record");
    same("the version", home.version(), 3)
}

fn a_group_takes_up_no_version_below_its_own() -> Result<(), String> {
    let mut own = Own::new(1);
    own.apply(5, &version_taken(3)).expect("a take-up");
    own.apply(6, &version_taken(2)).expect("a take-up");
    same("the version taken", own.version(), Some((3, 5)))
}

/// `meta-catalog.5`'s guard in `Own::apply`.
fn a_group_takes_up_no_settings_below_its_own() -> Result<(), String> {
    let mut own = Own::new(1);
    own.apply(5, &settings_taken(3)).expect("a take-up");
    own.apply(6, &settings_taken(2)).expect("a take-up");
    same("the settings taken", own.settings(), Some((3, 5)))
}

/// `fold-version.6`: `C` has not said it runs `(1, 2)`.
fn a_fold_raise_waits_for_every_copy_of_the_group() -> Result<(), String> {
    let mut b = healthy().build();
    all_say(&mut b, &[A, B], 1, &[(1, 1), (1, 2)]);
    all_say(&mut b, &[C], 1, &[(1, 1)]);
    let (v, l) = (peers(&[A, B, C]), Vec::new());
    hold(!fold_raise((1, 2), &v, &l, &b.machines, &b.codes), "a fold raise past a copy that cannot run it")?;
    all_say(&mut b, &[C], 1, &[(1, 1), (1, 2)]);
    hold(fold_raise((1, 2), &v, &l, &b.machines, &b.codes), "no fold raise once every copy runs it")?;
    let n = row_of(&b, B);
    b.codes.down(n);
    hold(!fold_raise((1, 2), &v, &l, &b.machines, &b.codes), "a fold raise with a copy down")
}

/// Group `A`, `B`, `C` with `D` a learner: `A`, `B` and `C` run `(1, 1)`
/// and `(1, 2)`, `D` runs `(1, 1)` alone.
fn with_an_old_learner() -> (Built, Vec<u64>, Vec<u64>) {
    let w = W {
        learners: vec![D],
        placement: vec![A, B, C, D],
        record: Some(updated(&[A, B, C], &[D], &[A, B, C, D], 10)),
        ..healthy()
    };
    let mut b = w.build();
    all_say(&mut b, &[A, B, C], 1, &[(1, 1), (1, 2)]);
    all_say(&mut b, &[D], 1, &[(1, 1)]);
    (b, peers(&[A, B, C]), peers(&[D]))
}

/// `fold-version.6` over a learner: `D` does not run `(1, 2)`, so it holds
/// the raise.
fn a_learner_holds_a_fold_raise() -> Result<(), String> {
    let (mut b, v, l) = with_an_old_learner();
    hold(!fold_raise((1, 2), &v, &l, &b.machines, &b.codes), "a fold raise past a learner that cannot run it")?;
    all_say(&mut b, &[D], 1, &[(1, 1), (1, 2)]);
    hold(fold_raise((1, 2), &v, &l, &b.machines, &b.codes), "no fold raise once the learner runs it")
}

/// `fold-version.1` over a learner: the first fold is the highest every
/// copy runs, the learner counted, `(1, 1)`.
fn a_learner_is_counted_for_the_first_fold() -> Result<(), String> {
    let (b, v, l) = with_an_old_learner();
    let me = Build::new(1, 1, &[(1, 1), (1, 2)]);
    same("the fold due", fold_due(Held::default(), &me, &v, &l, &b.machines, &b.codes), Some((1, 1)))
}

/// `fold-version.1`: the highest fold every copy runs, `(1, 1)`.
fn a_log_that_names_no_fold_gets_the_highest_every_copy_runs() -> Result<(), String> {
    let mut b = healthy().build();
    all_say(&mut b, &[A, B], 1, &[(1, 1), (1, 2)]);
    all_say(&mut b, &[C], 1, &[(1, 1)]);
    let me = Build::new(1, 1, &[(1, 1), (1, 2)]);
    let v = peers(&[A, B, C]);
    same("the fold due", fold_due(Held::default(), &me, &v, &[], &b.machines, &b.codes), Some((1, 1)))?;
    all_say(&mut b, &[C], 1, &[(1, 1), (1, 2)]);
    same("every copy runs both", fold_due(Held::default(), &me, &v, &[], &b.machines, &b.codes), Some((1, 2)))
}

fn a_log_that_names_a_fold_gets_none() -> Result<(), String> {
    let mut b = healthy().build();
    all_say(&mut b, &[A, B, C], 1, &[(1, 1)]);
    let held = Held { fold: Some((1, 1)), version: 0, settings: 0 };
    same("the fold due", fold_due(held, &build(1, 1), &peers(&[A, B, C]), &[], &b.machines, &b.codes), None)
}

/// A home table with `settings` v1 (heals'), and `extra` records after.
fn home_with(extra: &[Vec<u8>]) -> Home {
    let mut home = Home::new();
    home.apply(1, &crate::heals::settings()).expect("a settings record");
    for (k, r) in (2u64..).zip(extra) {
        home.apply(k, r).expect("a record");
    }
    home
}

/// The take-up of group 1, whose copies `A`, `B` and `C` each said they
/// speak versions 1 to 3.
fn take_of(home: &Home, own: &Own, me: &Build) -> Option<Take> {
    let mut b = healthy().build();
    all_say(&mut b, &[A, B, C], 3, &[(1, 1)]);
    take(home, own, me, &peers(&[A, B, C]), &[], &b.machines, &b.codes)
}

/// `meta-catalog.5`.
fn a_group_takes_up_the_settings_the_home_table_holds() -> Result<(), String> {
    let home = home_with(&[]);
    same("the take-up", take_of(&home, &Own::new(1), &build(1, 1)), Some(Take::Settings(1)))
}

fn a_group_takes_up_nothing_it_has() -> Result<(), String> {
    let home = home_with(&[version(1)]);
    let mut own = Own::new(1);
    own.apply(3, &settings_taken(1)).expect("a take-up");
    same("a version to take", take_of(&home, &own, &build(1, 1)), Some(Take::Version(1)))?;
    own.apply(4, &version_taken(1)).expect("a take-up");
    same("nothing left", take_of(&home, &own, &build(1, 1)), None)
}

/// The format model's `rtake`: a leader on a build that cannot speak 2
/// does not take 2 up.
fn a_raised_version_is_taken_up_only_under_a_leader_that_speaks_it() -> Result<(), String> {
    let home = home_with(&[version(2)]);
    let mut own = Own::new(1);
    own.apply(3, &settings_taken(1)).expect("a take-up");
    same("an old leader", take_of(&home, &own, &build(1, 1)), None)?;
    same("a new leader", take_of(&home, &own, &build(1, 2)), Some(Take::Version(2)))
}

/// The format model's `rtake` over the group's own config: the home
/// table holds 2 and the leader speaks it, but `C`, a voter, speaks 1, and
/// then `D`, a learner, has said nothing: no take-up, so no copy of the
/// group runs under a version it cannot speak (G10's review: as first
/// built, only the leader's build was read).
fn a_take_up_waits_for_every_copy_of_the_groups_config() -> Result<(), String> {
    let home = home_with(&[version(2)]);
    let own = took(1);
    let w = W {
        learners: vec![D],
        placement: vec![A, B, C, D],
        record: Some(updated(&[A, B, C], &[D], &[A, B, C, D], 10)),
        ..healthy()
    };
    let mut b = w.build();
    let (v, l) = (peers(&[A, B, C]), peers(&[D]));
    all_say(&mut b, &[A, B], 2, &[(1, 1)]);
    all_say(&mut b, &[C], 1, &[(1, 1)]);
    let me = build(1, 2);
    same("a voter that speaks 1", take(&home, &own, &me, &v, &l, &b.machines, &b.codes), None)?;
    all_say(&mut b, &[C], 2, &[(1, 1)]);
    same("a learner that said nothing", take(&home, &own, &me, &v, &l, &b.machines, &b.codes), None)?;
    all_say(&mut b, &[D], 2, &[(1, 1)]);
    same("every copy speaks 2", take(&home, &own, &me, &v, &l, &b.machines, &b.codes), Some(Take::Version(2)))
}

/// The home group takes nothing up: its own settings and version records
/// are in force once applied, as the format model's alter has only the
/// other groups take up (G10's review: as first built, it took its own
/// settings up).
fn the_home_group_takes_nothing_up() -> Result<(), String> {
    let home = home_with(&[version(2)]);
    same("the home group's take-up", take_of(&home, &Own::new(0), &build(1, 2)), None)
}

/// A gate read on `home`, the group's own records `own`, `build` and
/// `held`.
fn gate(home: &Home, own: &Own, build: &Build, held: Held) -> Gate {
    let mut g = Gate::new();
    g.read(home, own, build, held);
    g
}

/// An own log that took settings `s` up at 3.
fn took(s: u64) -> Own {
    let mut own = Own::new(1);
    own.apply(3, &settings_taken(s)).expect("a take-up");
    own
}

/// `meta-catalog.4`.
fn every_write_is_refused_while_the_gate_is_read_only() -> Result<(), String> {
    let home = home_with(&[settings(2, &HASH, Some("a move"))]);
    let g = gate(&home, &took(2), &build(1, 1), Held::default());
    same("the refusal", g.writes(), READ_ONLY)?;
    same("the reason", home.settings().map(|s| s.reason.as_str()), Some("a move"))
}

fn an_open_gate_judges_every_write() -> Result<(), String> {
    let home = home_with(&[]);
    same("the refusal", gate(&home, &took(1), &build(1, 1), Held::default()).writes(), 0)
}

fn the_gate_opens_again_with_the_settings() -> Result<(), String> {
    let home = home_with(&[settings(2, &HASH, Some("a move")), settings(3, &HASH, None)]);
    same("the refusal", gate(&home, &took(3), &build(1, 1), Held::default()).writes(), 0)
}

/// The group took up 2, read-only, but this thread's table still holds 1,
/// open: the gate in force is not known, so the write waits.
fn a_table_behind_the_groups_take_up_waits() -> Result<(), String> {
    let home = home_with(&[]);
    same("the refusal", gate(&home, &took(2), &build(1, 1), Held::default()).writes(), RETRY)
}

/// The group took settings 1 up and its held log holds a take-up of 2,
/// read-only, not yet applied; this thread's table still holds 1, open:
/// the gate in force is not known, so the write waits (G10's review: as
/// first built, `Held` named no settings take-up and the write was
/// judged).
fn a_settings_take_up_held_and_not_applied_holds_writes() -> Result<(), String> {
    let held = Held { settings: 2, ..Held::default() };
    let g = gate(&home_with(&[]), &took(1), &build(1, 1), held);
    same("the table behind", g.writes(), RETRY)?;
    let g = gate(&home_with(&[settings(2, &HASH, Some("a move"))]), &took(1), &build(1, 1), held);
    same("the table caught up", g.writes(), READ_ONLY)
}

/// The group took version 2 up, which this build speaks, but this
/// thread's table still holds 1: the gate in force is not known, so the
/// write waits.
fn a_table_behind_the_groups_version_take_up_waits() -> Result<(), String> {
    let home = home_with(&[version(1)]);
    let mut own = took(1);
    own.apply(4, &version_taken(2)).expect("a take-up");
    let g = gate(&home, &own, &build(1, 2), Held { version: 2, ..Held::default() });
    hold(g.stands(), "a copy that speaks both does not stand")?;
    same("the refusal", g.writes(), RETRY)
}

/// The format model's `stand` and `rtake`: the group took 2 up; this build
/// speaks 1.
fn a_copy_that_cannot_speak_its_groups_version_takes_no_write() -> Result<(), String> {
    let home = home_with(&[version(2)]);
    let mut own = took(1);
    own.apply(4, &version_taken(2)).expect("a take-up");
    let g = gate(&home, &own, &build(1, 1), Held { fold: None, version: 2, settings: 0 });
    same("the refusal", g.writes(), RETRY)?;
    hold(!g.stands(), "a copy that cannot speak its group's version stands")
}

/// `fold-version.5` and the format model's `stand`: a fold record appended,
/// not yet applied, that this build cannot run.
fn a_copy_that_cannot_run_its_held_fold_does_not_stand() -> Result<(), String> {
    let home = home_with(&[]);
    let g = gate(&home, &took(1), &build(1, 1), Held { fold: Some((1, 3)), version: 0, settings: 0 });
    hold(!g.stands(), "a copy that cannot run its held fold stands")?;
    same("the refusal", g.writes(), RETRY)?;
    let g = gate(&home, &took(1), &build(1, 1), Held { fold: Some((1, 1)), version: 0, settings: 0 });
    hold(g.stands(), "a copy that runs its held fold does not stand")
}

/// The home table holds 2; this build speaks 1: it does not stand, and a
/// leader takes no write while it hands the group away.
fn a_copy_raised_past_its_build_in_the_home_table_does_not_stand() -> Result<(), String> {
    let home = home_with(&[version(2)]);
    let g = gate(&home, &took(1), &build(1, 1), Held::default());
    hold(!g.stands(), "a copy whose home table names a version it cannot speak stands")?;
    same("the refusal", g.writes(), RETRY)
}

/// `rtake`: the home table holds 2, the group has not taken it up, and
/// this build speaks 1 and 2: the group runs at 1 until its take-up.
fn the_version_in_force_is_the_groups_take_up() -> Result<(), String> {
    let home = home_with(&[version(2)]);
    let g = gate(&home, &took(1), &build(1, 2), Held { fold: None, version: 1, settings: 0 });
    same("the refusal", g.writes(), 0)?;
    hold(g.stands(), "a copy that speaks both does not stand")
}

/// `fold-version.4`.
fn a_copy_applies_only_under_a_fold_it_runs() -> Result<(), String> {
    let home = home_with(&[]);
    let mut own = took(1);
    own.apply(4, &fold((1, 3))).expect("a fold record");
    let g = gate(&home, &own, &build(1, 1), Held { fold: Some((1, 3)), version: 0, settings: 0 });
    same("the fold in force", g.fold(), Some((1, 3)))?;
    hold(!g.applies(), "a copy applies under a fold it cannot run")
}

fn the_fold_in_force_moves_at_its_entry() -> Result<(), String> {
    let home = home_with(&[]);
    let mut own = took(1);
    own.apply(4, &fold((1, 1))).expect("a fold record");
    let me = Build::new(1, 1, &[(1, 1), (1, 2)]);
    let g = gate(&home, &own, &me, Held { fold: Some((1, 2)), version: 0, settings: 0 });
    same("before the new fold's entry", (g.fold(), g.applies()), (Some((1, 1)), true))?;
    own.apply(5, &fold((1, 2))).expect("a fold record");
    let g = gate(&home, &own, &me, Held { fold: Some((1, 2)), version: 0, settings: 0 });
    same("after it", (g.fold(), g.applies()), (Some((1, 2)), true))
}

/// `cluster-version.3`: `B` is gone and `D` a spare; the home table holds
/// version 2, which `D` has not said it speaks.
fn a_machine_that_has_not_said_it_speaks_the_version_is_not_made_a_copy() -> Result<(), String> {
    let w = healthy().st(B, St::Gone).with(D, UP);
    let mut b = w.build();
    b.home.apply(20, &version(2)).expect("a version record");
    let got = b.step(NOW);
    hold(
        !matches!(&got, Got::Place(p) if p.contains(&D)),
        &format!("a machine that never said it speaks 2 placed: {got:?}"),
    )?;
    let mut b = w.build();
    b.home.apply(20, &version(2)).expect("a version record");
    let n = row_of(&b, D);
    b.codes.spoke(n, 1, 2, &[(1, 1)]);
    let got = b.step(NOW);
    hold(matches!(&got, Got::Place(p) if p.contains(&D)), &format!("a machine that speaks 2 not placed: {got:?}"))?;
    hold(version::joins(&b.codes, n, &b.home, &b.own), "the join's check at 2")?;
    b.home.apply(21, &version(3)).expect("a version record");
    hold(!version::joins(&b.codes, n, &b.home, &b.own), "the join's check at 3")
}

/// `cluster-version.3` over the group's own take-up: group 1 took 2 up
/// while this thread's table still holds 1, and `D` speaks 1 alone, so it
/// is no copy for the group (G10's review: as first built, the home
/// table's version alone was read).
fn a_join_reads_the_groups_take_up_where_the_table_lags() -> Result<(), String> {
    let mut b = healthy().with(D, UP).build();
    b.home.apply(20, &version(1)).expect("a version record");
    let n = row_of(&b, D);
    b.codes.spoke(n, 1, 1, &[(1, 1)]);
    let mut own = took(1);
    own.apply(4, &version_taken(2)).expect("a take-up");
    hold(version::joins(&b.codes, n, &b.home, &took(1)), "refused at the table's version")?;
    hold(!version::joins(&b.codes, n, &b.home, &own), "a machine that speaks 1 joins a group that took 2 up")
}

fn the_resource_check_refuses_a_build_that_cannot_speak_the_version() -> Result<(), String> {
    let home = home_with(&[version(2)]);
    same("an old build", check(&build(1, 1), &home), Err(Unfit { lowest: 1, highest: 1, needs: 2 }))?;
    same("a new build", check(&build(1, 2), &home), Ok(()))
}

/// `meta-catalog.1`.
fn an_open_with_the_records_options_and_an_allowed_hash_is_taken() -> Result<(), String> {
    let s = held_settings(1, &HASH, None);
    same("the open", open(&OPTIONS, &HASH, Some(&s), None), Ok(()))
}

fn an_open_with_other_options_is_refused() -> Result<(), String> {
    let s = held_settings(1, &HASH, None);
    let other = [wire::value::OBJECT, 1, 1, b'a', wire::value::TRUE];
    same("the open", open(&other, &HASH, Some(&s), None), Err(Differs::Options))
}

fn an_open_whose_hash_is_not_allowed_is_refused() -> Result<(), String> {
    let s = held_settings(1, &HASH, None);
    same("the open", open(&OPTIONS, &NEW, Some(&s), None), Err(Differs::Hash))
}

/// An alter in progress allows the new build's hash beside the old one.
fn an_open_with_other_options_is_taken_while_an_alter_allows_its_hash() -> Result<(), String> {
    let s = held_settings(2, &both(), None);
    let other = [wire::value::OBJECT, 1, 1, b'a', wire::value::TRUE];
    same("the open", open(&other, &NEW, Some(&s), None), Ok(()))
}

/// The format model's `peerset`: the copy's own table holds version 1,
/// which allows only the old hash; a live peer's check handed out 2.
fn a_returning_copy_opens_against_a_live_peers_newer_settings() -> Result<(), String> {
    let mine = held_settings(1, &HASH, None);
    let peers = held_settings(2, &both(), None);
    same("the open", open(&OPTIONS, &NEW, Some(&mine), Some(&peers)), Ok(()))
}

fn an_older_peer_record_does_not_override_the_copys_own() -> Result<(), String> {
    let mine = held_settings(2, &NEW, None);
    let peers = held_settings(1, &HASH, None);
    same("the open", open(&OPTIONS, &HASH, Some(&mine), Some(&peers)), Err(Differs::Hash))
}

/// `meta-catalog.2`: every copy runs only the old hash.
fn an_alter_drops_no_hash_a_copy_still_runs_alone() -> Result<(), String> {
    let mut b = healthy().build();
    hold(!alter(&NEW, &b.home, &b.machines, &b.codes), "an alter dropped the hash every copy runs")?;
    hold(alter(&both(), &b.home, &b.machines, &b.codes), "an alter that adds the new hash refused")?;
    for l in [B, C] {
        let n = row_of(&b, l);
        b.codes.said(n, &NEW);
    }
    b.codes.said(0, &NEW);
    hold(alter(&NEW, &b.home, &b.machines, &b.codes), "an alter after the roll refused")?;
    let _ = peer(A);
    Ok(())
}
