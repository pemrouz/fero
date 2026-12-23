//! The refusal's rows (HEAL 2.11, "As built in the kernel"): a thread's
//! [`Space`] alone, then one group judging each kind of write while its
//! flag says short, and once it is freed.

use kernel::full::Space;
use wire::hand::Outcome;
use wire::value::Value;

use super::*;

/// Every kind of write a row sends, data or not, each on rows of its own
/// so none reads another's.
pub const KINDS: &[It] = &[
    It::Set("s1", 1),
    It::Field("o", "g", 2),
    It::Insert("i1", 3),
    It::Remove("r1"),
    It::Unset("o", "f"),
    It::GuardedSet("o", 4),
    It::GuardedRemove("r2"),
    It::Add("o", "n", 5),
    It::Max("o", "m", 6),
    It::Merge("o", "k", 7),
    It::Touch("o", 9_000),
    It::Ttl("t1", 8, 9_000),
    It::MarkedSet("d1", 9),
    It::MarkedRemove("d2"),
    It::Bare(0),
    It::RoomSet("room1", &[("x", 1), ("y", 2)]),
    It::RoomRemove("room2"),
];

/// A group whose rows each kind reads: `o` an object with `f` and `n`,
/// `r1`, `r2` and `d2` ints, and rooms `room1` and `room2` with one row.
fn ready() -> J {
    let mut j = J::new();
    for it in [
        It::Merge("o", "f", 1),
        It::Field("o", "n", 1),
        It::Set("r1", 1),
        It::Set("r2", 2),
        It::RoomSet("room1", &[("x", 0)]),
        It::RoomSet("room2", &[("z", 0)]),
    ] {
        let (_, now) = j.ask(&it);
        assert!(now.is_empty(), "the ready rows are taken: {it:?} {now:?}");
        let (_, sent) = j.through();
        assert!(sent.iter().all(|s| s.3 == 0), "the ready rows are taken: {it:?} {sent:?}");
    }
    let (_, now) = j.ask(&It::MarkedSet("d2", 1));
    assert!(now.is_empty(), "the ready rows are taken: {now:?}");
    j.through();
    j
}

/// One ask of `it` on `j`: its answers at once, the open batch's records
/// it added, and the answers its batch's commit sent.
fn one(j: &mut J, it: &It) -> (Vec<Said>, u32, Vec<Said>) {
    let before = j.records();
    let (_, now) = j.ask(it);
    let added = j.records() - before;
    let (_, sent) = j.through();
    (now, added, sent)
}

// --- A thread's space -------------------------------------------------

/// Before any post a space is not short, whatever its reserve and room:
/// slice 1 posts none, so it changes nothing.
fn space_with_nothing_posted_is_not_short() -> Result<(), String> {
    let s = space();
    same("short", s.short(), false)?;
    same("free", s.free(), None)?;
    same("threshold", s.threshold(), THRESHOLD)
}

/// Free space below the reserve plus the snapshot room is short, and the
/// post says it changed.
fn space_below_the_threshold_is_short() -> Result<(), String> {
    let mut s = space();
    same("told", s.post(THRESHOLD - 1, 0), true)?;
    same("short", s.short(), true)?;
    same("free", s.free(), Some(THRESHOLD - 1))
}

/// Exactly at the threshold is not short; one byte under is.
fn space_exactly_at_the_threshold_is_not_short() -> Result<(), String> {
    let mut s = space();
    same("told at it", s.post(THRESHOLD, 0), false)?;
    same("short at it", s.short(), false)?;
    same("told past it", s.post(THRESHOLD + 1, 0), false)?;
    same("told under it", s.post(THRESHOLD - 1, 0), true)?;
    same("short under it", s.short(), true)
}

/// Short goes only at the threshold plus the band, 1 MiB: at the
/// threshold, and one byte under the band, it stays.
fn space_short_goes_only_past_the_band() -> Result<(), String> {
    let mut s = space();
    same("told under it", s.post(THRESHOLD - 1, 0), true)?;
    same("told at it", s.post(THRESHOLD, 0), false)?;
    same("short at it", s.short(), true)?;
    same("told a byte under the band", s.post(THRESHOLD + BAND - 1, 0), false)?;
    same("short a byte under the band", s.short(), true)?;
    same("told at the band", s.post(THRESHOLD + BAND, 0), true)?;
    same("short at the band", s.short(), false)?;
    same("told at the threshold, not short", s.post(THRESHOLD, 0), false)?;
    same("not short at the threshold", s.short(), false)
}

/// Free space that moves about the threshold by less than the band flips
/// short once, not at each post, so a follower's full flag holds still.
fn space_moving_about_the_threshold_flips_short_once() -> Result<(), String> {
    let mut s = space();
    let posts = [THRESHOLD + 10, THRESHOLD - 10, THRESHOLD + 10, THRESHOLD - 10, THRESHOLD + BAND / 2, THRESHOLD];
    let told: Vec<bool> = posts.iter().map(|&f| s.post(f, 0)).collect();
    same("told", told, vec![false, true, false, false, false, false])?;
    same("short at the end", s.short(), true)
}

/// Space short, then freed, then short again: each change told once, a
/// post that changes nothing told as none.
fn space_freed_and_short_again_tells_each_change() -> Result<(), String> {
    let mut s = space();
    let posts = [THRESHOLD / 2, THRESHOLD / 3, THRESHOLD * 2, THRESHOLD * 3, 0, 0, THRESHOLD, THRESHOLD + BAND];
    let told: Vec<bool> = posts.iter().map(|&f| s.post(f, 0)).collect();
    same("told", told, vec![true, false, true, false, true, false, false, true])?;
    same("short at the end", s.short(), false)
}

/// A new reserve or snapshot room judges the last post again, and says
/// whether short changed; short goes past the band of the new threshold.
fn space_follows_a_new_reserve_or_room() -> Result<(), String> {
    let mut s = space();
    s.post(THRESHOLD + 10, 0);
    same("a room 10 bytes larger", s.room(ROOM + 10), false)?;
    same("not short at it", s.short(), false)?;
    same("a room 11 bytes larger", s.room(ROOM + 11), true)?;
    same("short", s.short(), true)?;
    same("a smaller reserve", s.reserve(RESERVE - 1), false)?;
    same("short within the band", s.short(), true)?;
    same("a smaller room", s.room(ROOM + 10 - BAND), true)?;
    same("not short again", s.short(), false)?;
    same("the threshold", s.threshold(), THRESHOLD + 10 - BAND - 1)
}

/// Each row handed `io` counts against the free space at once, between
/// two posts: the rows taken past the last post make space short with no
/// post at all.
fn space_counts_each_row_handed_between_two_posts() -> Result<(), String> {
    let mut s = space();
    s.post(THRESHOLD + 3 * BAND, 0);
    same("a row of 1 MiB", s.spent(BAND), false)?;
    same("free less it", s.free(), Some(THRESHOLD + 2 * BAND))?;
    same("a row of 2 MiB, to the threshold", s.spent(2 * BAND), false)?;
    same("not short at it", s.short(), false)?;
    same("one byte more", s.spent(1), true)?;
    same("short", s.short(), true)?;
    same("free", s.free(), Some(THRESHOLD - 1))
}

/// A post holds only the rows `io` wrote before it read the free space:
/// the rows handed since, still queued, count on. Freed space comes back
/// past the band only once the rows left are written.
fn space_a_post_holds_only_the_rows_written_before_it() -> Result<(), String> {
    let mut s = space();
    s.post(THRESHOLD + 2 * BAND, 0);
    same("3 MiB handed", s.spent(3 * BAND), true)?;
    // io wrote 1 MiB of them before its read: the disk lost that MiB.
    same("1 MiB written", s.post(THRESHOLD + BAND, BAND), false)?;
    same("free less the 2 MiB queued", s.free(), Some(THRESHOLD - BAND))?;
    // A trim freed 4 MiB as io wrote the rest.
    same("freed, the rest written", s.post(THRESHOLD + 3 * BAND, 2 * BAND), true)?;
    same("free", s.free(), Some(THRESHOLD + 3 * BAND))?;
    same("written more than was handed", s.post(THRESHOLD, 7 * BAND), false)?;
    same("free at the threshold", s.free(), Some(THRESHOLD))
}

/// Rows handed before the first post count once it comes; with nothing
/// posted the space is never short, whatever is handed.
fn space_rows_before_the_first_post_count_from_it() -> Result<(), String> {
    let mut s = space();
    same("handed with nothing posted", s.spent(u64::MAX), false)?;
    same("free", s.free(), None)?;
    let mut s = space();
    s.spent(BAND);
    same("posted past the threshold by less", s.post(THRESHOLD + BAND - 1, 0), true)?;
    same("free", s.free(), Some(THRESHOLD - 1))
}

/// A reserve and room that pass `u64` make the threshold `u64::MAX`, never
/// a wrapped small one.
fn space_threshold_saturates() -> Result<(), String> {
    let mut s = Space::new();
    s.reserve(u64::MAX - 5);
    s.room(10);
    same("threshold", s.threshold(), u64::MAX)?;
    s.post(u64::MAX - 1, 0);
    same("short under it", s.short(), true)?;
    s.post(u64::MAX, 0);
    same("short at it, the band saturated too", s.short(), false)
}

// --- One group --------------------------------------------------------

/// A group told nothing, as slice 1's never is: every kind of write is
/// judged as before, none refused `disk-full`.
fn a_group_never_told_short_takes_every_kind() -> Result<(), String> {
    let mut j = ready();
    let s = space();
    j.short(s.short());
    for it in KINDS {
        let (now, _, sent) = one(&mut j, it);
        not_refused(&format!("{it:?} at once"), &now)?;
        not_refused(&format!("{it:?} at the commit"), &sent)?;
    }
    Ok(())
}

/// While short, each data write is refused `disk-full` at once, to its own
/// ask, and leaves no record and no answer waiting.
fn each_data_write_is_refused_while_short() -> Result<(), String> {
    for it in KINDS.iter().filter(|it| it.data()) {
        let mut j = ready();
        j.short(true);
        let (number, now) = j.ask(it);
        refused(&format!("{it:?}"), &now, 1, number)?;
        same(&format!("{it:?}: records"), j.records(), 0)?;
        same(&format!("{it:?}: waiting"), j.waiting(), Vec::new())?;
    }
    Ok(())
}

/// While short, each write that is not data (a remove of a row, of a
/// field, guarded, marked, of a room, and a bare mark) is judged as a
/// group never short judges it: the same answers, records and rows.
fn each_remove_and_bare_mark_is_taken_while_short() -> Result<(), String> {
    for it in KINDS.iter().filter(|it| !it.data()) {
        let (mut short, mut plain) = (ready(), ready());
        short.short(true);
        let a = one(&mut short, it);
        let b = one(&mut plain, it);
        same(&format!("{it:?}: answers, records, commit"), a.clone(), b)?;
        hold(a.1 > 0, &format!("{it:?}: took no record"))?;
        same(&format!("{it:?}: rows"), short.rows(), plain.rows())?;
        same(&format!("{it:?}: log end"), short.end(), plain.end())?;
    }
    Ok(())
}

/// A refused write changes nothing at the log end, and its stream's mark
/// does not move: the same number sent again once space is freed is taken
/// as new, not answered as a repeat.
fn a_refused_write_changes_nothing() -> Result<(), String> {
    let mut j = ready();
    let (end, rows) = (j.end(), j.rows());
    j.short(true);
    let number = j.next;
    let now = j.ask_as(&It::Set("s", 1), number);
    refused("the set", &now, 1, number)?;
    same("log end", j.end(), end)?;
    same("rows", j.rows(), rows)?;
    j.short(false);
    let again = j.ask_as(&It::Set("s", 1), number);
    same("sent again", again, Vec::new())?;
    same("records", j.records(), 1)?;
    let (_, sent) = j.through();
    same("its answer at the commit", codes(&sent), vec![0])
}

/// Freed past the band, the next data write is taken at once, with no
/// other step.
fn a_write_is_taken_again_once_freed() -> Result<(), String> {
    let mut j = ready();
    let mut s = space();
    j.short(s.post(THRESHOLD - 1, 0) && s.short());
    let (n, now) = j.ask(&It::Set("s", 1));
    refused("while short", &now, 1, n)?;
    if s.post(THRESHOLD + BAND, 0) {
        j.short(s.short());
    }
    let (_, now) = j.ask(&It::Set("s", 1));
    same("freed", now, Vec::new())?;
    same("records", j.records(), 1)
}

/// Free space exactly at the threshold takes a write; one byte under
/// refuses it.
fn a_write_at_exactly_the_threshold_is_taken() -> Result<(), String> {
    let mut j = ready();
    let mut s = space();
    s.post(THRESHOLD, 0);
    j.short(s.short());
    let (_, now) = j.ask(&It::Set("s", 1));
    same("at the threshold", now, Vec::new())?;
    s.post(THRESHOLD - 1, 0);
    j.short(s.short());
    let (n, now) = j.ask(&It::Set("s", 2));
    refused("one byte under", &now, 1, n)
}

/// The rows a group takes between two posts stop once they reach the
/// threshold, with the snapshot room of an empty resource (64 KiB): each
/// batch sealed is handed `io` and counted, and past the threshold the
/// group takes only the one batch that crossed it.
fn the_rows_taken_between_two_posts_stop_at_the_threshold() -> Result<(), String> {
    const MARGIN: u64 = 16 << 10;
    const NAMES: [&str; 16] =
        ["l0", "l1", "l2", "l3", "l4", "l5", "l6", "l7", "l8", "l9", "la", "lb", "lc", "ld", "le", "lf"];
    let mut j = ready();
    let mut s = Space::new();
    s.reserve(RESERVE);
    s.room(64 << 10);
    s.post(RESERVE + (64 << 10) + MARGIN, 0);
    j.short(s.short());
    let (mut taken, mut last) = (0u64, 0u64);
    for k in 0..200 {
        let answers: Vec<Said> = NAMES.iter().flat_map(|r| j.ask(&It::Set(r, k)).1).collect();
        if !answers.is_empty() {
            same("refused, each", codes(&answers), vec![DISK_FULL; NAMES.len()])?;
            return hold(
                taken > MARGIN && taken - last <= MARGIN,
                &format!("{taken} bytes taken past a margin of {MARGIN}, the last batch {last}"),
            );
        }
        let (data, _) = j.through();
        last = u64::try_from(data.len()).unwrap();
        taken += last;
        if s.spent(last) {
            j.short(s.short());
        }
    }
    Err(format!("never refused: {taken} bytes taken with no post, past a margin of {MARGIN}"))
}

/// Short and freed within one open batch: a set taken, then while short a
/// set refused and a remove taken, then freed a set taken; the batch holds
/// the three taken, in order.
fn short_and_freed_within_one_batch() -> Result<(), String> {
    let mut j = ready();
    let (a, now) = j.ask(&It::Set("a", 1));
    same("a", now, Vec::new())?;
    j.short(true);
    let (b, now) = j.ask(&It::Set("b", 2));
    refused("b", &now, 1, b)?;
    let (ra, now) = j.ask(&It::Remove("r1"));
    same("the remove", now, Vec::new())?;
    j.short(false);
    let (c, now) = j.ask(&It::Set("c", 3));
    same("c", now, Vec::new())?;
    same("records", j.records(), 3)?;
    let (_, sent) = j.through();
    let numbers: Vec<u64> = sent.iter().map(|s| s.1).collect();
    same("answered at the commit", numbers, vec![a, ra, c])?;
    same("codes", codes(&sent), vec![0, 0, 0])
}

/// Short and freed across batches: a batch sealed while short holds only
/// the remove, and the set refused in it is taken in a later batch.
fn short_and_freed_across_batches() -> Result<(), String> {
    let mut j = ready();
    j.ask(&It::Set("a", 1));
    let (one_batch, _) = j.through();
    hold(!one_batch.is_empty(), "the first batch")?;
    j.short(true);
    let (b, now) = j.ask(&It::Set("b", 2));
    refused("b while short", &now, 1, b)?;
    j.ask(&It::Remove("a"));
    same("records while short", j.records(), 1)?;
    let (_, sent) = j.through();
    same("the short batch's answers", codes(&sent), vec![0])?;
    let (_, now) = j.ask(&It::Set("b", 2));
    refused("b still short", &now, 1, j.next - 1)?;
    j.short(false);
    let (_, now) = j.ask(&It::Set("b", 2));
    same("b freed", now, Vec::new())?;
    let (_, sent) = j.through();
    same("the freed batch's answers", codes(&sent), vec![0])
}

/// A batch of removes alone is taken while short, as a group never short
/// takes it.
fn a_batch_of_removes_is_taken_while_short() -> Result<(), String> {
    let (mut short, mut plain) = (ready(), ready());
    short.short(true);
    let its = [It::Remove("r1"), It::Unset("o", "f"), It::GuardedRemove("r2")];
    let a = short.batch(&its).1;
    let b = plain.batch(&its).1;
    same("at once", a, b)?;
    same("records", short.records(), plain.records())?;
    hold(short.records() > 0, "the batch took records")?;
    same("at the commit", short.through().1, plain.through().1)?;
    same("rows", short.rows(), plain.rows())
}

/// A batch with one data write among its removes is refused whole, at
/// once: nothing of it is taken.
fn a_batch_with_one_set_is_refused_whole() -> Result<(), String> {
    let mut j = ready();
    let rows = j.rows();
    j.short(true);
    let (n, now) = j.batch(&[It::Remove("r1"), It::Set("s", 1), It::Remove("r2")]);
    refused("the batch", &now, 1, n)?;
    same("records", j.records(), 0)?;
    j.through();
    same("rows", j.rows(), rows)
}

/// A batch whose last write is its one data write is refused too: every
/// write is read, not the first alone.
fn a_batch_whose_last_write_is_a_set_is_refused() -> Result<(), String> {
    let mut j = ready();
    j.short(true);
    let (n, now) = j.batch(&[It::Remove("r1"), It::Unset("o", "f"), It::Field("o", "q", 1)]);
    refused("the batch", &now, 1, n)?;
    same("records", j.records(), 0)
}

/// A room's set is data and refused; its remove is taken.
fn a_room_set_is_refused_and_its_remove_taken() -> Result<(), String> {
    let mut j = ready();
    j.short(true);
    let (n, now) = j.ask(&It::RoomSet("room1", &[("w", 1)]));
    refused("the room's set", &now, 1, n)?;
    same("records after the set", j.records(), 0)?;
    let (_, now) = j.ask(&It::RoomRemove("room1"));
    same("the room's remove", now, Vec::new())?;
    hold(j.records() > 0, "the room's remove took its records")
}

/// A deriver's marked set is refused; its marked remove and its bare mark
/// are taken.
fn a_deriver_s_set_is_refused_its_remove_and_bare_mark_taken() -> Result<(), String> {
    let mut j = ready();
    j.short(true);
    let (n, now) = j.ask(&It::MarkedSet("d3", 1));
    refused("the marked set", &now, 1, n)?;
    let (_, now) = j.ask(&It::MarkedRemove("d2"));
    not_refused("the marked remove", &now)?;
    let (_, now) = j.ask(&It::Bare(1));
    not_refused("the bare mark", &now)?;
    same("records", j.records(), 2)
}

/// A call is taken while short: its take record holds no change.
fn a_call_is_taken_while_short() -> Result<(), String> {
    let mut j = ready();
    j.short(true);
    let (_, now) = j.call("c");
    same("at once", now, Vec::new())?;
    same("records", j.records(), 1)
}

/// While short, a hand-in's data changes are refused `disk-full` to the
/// call, each by its number in the run, and its removes are taken.
fn a_hand_in_s_sets_are_refused_and_its_removes_taken() -> Result<(), String> {
    let mut j = ready();
    let call = j.running("c");
    j.short(true);
    let (now, numbers) =
        j.hand(call, &[(1, It::Set("h", 1)), (2, It::Remove("r1")), (3, It::Field("o", "q", 1))], false);
    same("the refusals", now, vec![(call.0, call.1, 0, DISK_FULL, None, None); 2])?;
    same("their numbers", numbers, vec![1, 3])?;
    same("records", j.records(), 1)
}

/// A hand-in taken whole that holds one data change is refused whole, at
/// once, at its first change; nothing of it is taken.
fn a_whole_hand_in_with_a_set_is_refused_whole() -> Result<(), String> {
    let mut j = ready();
    let call = j.running("c");
    let rows = j.rows();
    j.short(true);
    let (now, numbers) = j.hand(call, &[(1, It::Remove("r1")), (2, It::Set("h", 1))], true);
    same("the refusal", now, vec![(call.0, call.1, 0, DISK_FULL, None, None)])?;
    same("answered at its first change", numbers, vec![1])?;
    same("records", j.records(), 0)?;
    j.through();
    same("rows", j.rows(), rows)
}

/// A whole hand-in's `disk-full` goes at once, as a split one's does, even
/// while an earlier write waits at the log end for its commit: it waits on
/// nothing (HEAL 2.11).
fn a_whole_hand_in_s_refusal_goes_at_once_behind_a_write_waiting() -> Result<(), String> {
    let mut j = ready();
    let call = j.running("c");
    let (_, now) = j.ask(&It::Set("x", 1));
    same("an earlier set taken", now, Vec::new())?;
    j.short(true);
    let (split, _) = j.hand(call, &[(1, It::Set("h", 1))], false);
    same("a split one's, at once", split, vec![(call.0, call.1, 0, DISK_FULL, None, None)])?;
    let (whole, numbers) = j.hand(call, &[(2, It::Set("h", 2))], true);
    same("a whole one's, at once", whole, vec![(call.0, call.1, 0, DISK_FULL, None, None)])?;
    same("by its number", numbers, vec![2])?;
    hold(j.waiting().iter().all(|a| a.3 != DISK_FULL), &format!("a refusal waits: {:?}", j.waiting()))
}

/// A hand-in taken whole across two partitions is refused
/// `cross-partition` while short, not `disk-full`: the page refuses it
/// after its own `cross-partition` and `too-large` (HEAL 2.11).
fn a_whole_hand_in_across_partitions_is_refused_cross_partition_while_short() -> Result<(), String> {
    let mut j = ready();
    let call = j.running("c");
    j.short(true);
    let (now, numbers) = j.hand(call, &[(1, It::Set("h", 1)), (2, It::Elsewhere("h", 2))], true);
    let mut answered = now;
    answered.extend(j.waiting());
    same("the refusal", codes(&answered), vec![CROSS_PARTITION])?;
    same("at its first change", numbers, vec![1])?;
    same("records", j.records(), 0)
}

/// A later copy of an ask (SHAPES 7.5 field 9 above 0) sent while short is
/// refused naming its own copy, which the client reads (client/DESIGN.md
/// 2.3 pick 17: a not-now refusal of a later copy is `unknown`).
fn a_later_copy_refused_while_short_names_its_copy() -> Result<(), String> {
    let mut j = ready();
    j.short(true);
    let number = j.next;
    let now = j.ask_copy(&It::Set("s", 1), number, 2);
    same("the refusal", now, vec![(1, number, 2, DISK_FULL, None, None)])?;
    let now = j.ask_copy(&It::Set("s", 1), number, 0);
    same("a first send's", now, vec![(1, number, 0, DISK_FULL, None, None)])
}

/// A hand-in taken whole of removes alone is taken while short.
fn a_whole_hand_in_of_removes_is_taken_while_short() -> Result<(), String> {
    let mut j = ready();
    let call = j.running("c");
    j.short(true);
    let (now, _) = j.hand(call, &[(1, It::Remove("r1")), (2, It::Unset("o", "f"))], true);
    not_refused("at once", &now)?;
    same("records", j.records(), 2)
}

/// A call's end is taken while short: the call is answered with its
/// value, not refused.
fn a_call_s_end_is_taken_while_short() -> Result<(), String> {
    let mut j = ready();
    let call = j.running("c");
    j.short(true);
    let value = enc(&Value::Int(7));
    let (now, _) = j.hand_ending(call, &[(1, It::Remove("r1"))], false, &Outcome::Ended(&value));
    let (_, sent) = j.through();
    let mut all = now;
    all.extend(sent);
    let ends: Vec<&Said> = all.iter().filter(|a| (a.0, a.1) == call).collect();
    hold(!ends.is_empty(), "the call is answered")?;
    not_refused("the call's answers", &all)
}

/// A row's ttl ends while short: the seal's expiry record is taken.
fn an_expiry_is_taken_while_short() -> Result<(), String> {
    let mut j = ready();
    j.ask(&It::Ttl("t", 1, 1_000));
    let at = j.clock;
    j.through();
    j.short(true);
    let data = j.seal_at(at + 5_000);
    hold(!data.is_empty(), "the expiry sealed while short")?;
    j.land(data);
    hold(j.rows().iter().all(|(k, _)| !k.ends_with(b"t")), "the row is gone")
}

/// The refusal comes before the stream check, as `retry` at the cap does:
/// a resend of a write already taken is refused while short, and answered
/// as the repeat it is once freed (HEAL 2.11; client/DESIGN.md 2.3 pick
/// 17 reads such a refusal of a later copy as `unknown`).
fn a_resend_while_short_is_refused_then_answered_as_a_repeat() -> Result<(), String> {
    let mut j = ready();
    let (n, _) = j.ask(&It::Set("s", 1));
    let (_, sent) = j.through();
    let version = sent.first().and_then(|a| a.4);
    hold(version.is_some(), "taken with a version")?;
    j.short(true);
    let now = j.ask_as(&It::Set("s", 1), n);
    refused("the resend while short", &now, 1, n)?;
    j.short(false);
    let now = j.ask_as(&It::Set("s", 1), n);
    let mut answered = now;
    answered.extend(j.waiting());
    same("the repeat", answered.iter().map(|a| (a.3, a.4)).collect::<Vec<_>>(), vec![(0, version)])
}

pub const ROWS: &[(&str, Row)] = &[
    ("space_with_nothing_posted_is_not_short", space_with_nothing_posted_is_not_short),
    ("space_below_the_threshold_is_short", space_below_the_threshold_is_short),
    ("space_exactly_at_the_threshold_is_not_short", space_exactly_at_the_threshold_is_not_short),
    ("space_short_goes_only_past_the_band", space_short_goes_only_past_the_band),
    ("space_moving_about_the_threshold_flips_short_once", space_moving_about_the_threshold_flips_short_once),
    ("space_freed_and_short_again_tells_each_change", space_freed_and_short_again_tells_each_change),
    ("space_follows_a_new_reserve_or_room", space_follows_a_new_reserve_or_room),
    ("space_threshold_saturates", space_threshold_saturates),
    ("space_counts_each_row_handed_between_two_posts", space_counts_each_row_handed_between_two_posts),
    ("space_a_post_holds_only_the_rows_written_before_it", space_a_post_holds_only_the_rows_written_before_it),
    ("space_rows_before_the_first_post_count_from_it", space_rows_before_the_first_post_count_from_it),
    ("a_group_never_told_short_takes_every_kind", a_group_never_told_short_takes_every_kind),
    ("each_data_write_is_refused_while_short", each_data_write_is_refused_while_short),
    ("each_remove_and_bare_mark_is_taken_while_short", each_remove_and_bare_mark_is_taken_while_short),
    ("a_refused_write_changes_nothing", a_refused_write_changes_nothing),
    ("a_write_is_taken_again_once_freed", a_write_is_taken_again_once_freed),
    ("a_write_at_exactly_the_threshold_is_taken", a_write_at_exactly_the_threshold_is_taken),
    ("the_rows_taken_between_two_posts_stop_at_the_threshold", the_rows_taken_between_two_posts_stop_at_the_threshold),
    ("short_and_freed_within_one_batch", short_and_freed_within_one_batch),
    ("short_and_freed_across_batches", short_and_freed_across_batches),
    ("a_batch_of_removes_is_taken_while_short", a_batch_of_removes_is_taken_while_short),
    ("a_batch_with_one_set_is_refused_whole", a_batch_with_one_set_is_refused_whole),
    ("a_batch_whose_last_write_is_a_set_is_refused", a_batch_whose_last_write_is_a_set_is_refused),
    ("a_room_set_is_refused_and_its_remove_taken", a_room_set_is_refused_and_its_remove_taken),
    (
        "a_deriver_s_set_is_refused_its_remove_and_bare_mark_taken",
        a_deriver_s_set_is_refused_its_remove_and_bare_mark_taken,
    ),
    ("a_call_is_taken_while_short", a_call_is_taken_while_short),
    ("a_hand_in_s_sets_are_refused_and_its_removes_taken", a_hand_in_s_sets_are_refused_and_its_removes_taken),
    ("a_whole_hand_in_with_a_set_is_refused_whole", a_whole_hand_in_with_a_set_is_refused_whole),
    (
        "a_whole_hand_in_s_refusal_goes_at_once_behind_a_write_waiting",
        a_whole_hand_in_s_refusal_goes_at_once_behind_a_write_waiting,
    ),
    ("a_whole_hand_in_of_removes_is_taken_while_short", a_whole_hand_in_of_removes_is_taken_while_short),
    (
        "a_whole_hand_in_across_partitions_is_refused_cross_partition_while_short",
        a_whole_hand_in_across_partitions_is_refused_cross_partition_while_short,
    ),
    ("a_later_copy_refused_while_short_names_its_copy", a_later_copy_refused_while_short_names_its_copy),
    ("a_call_s_end_is_taken_while_short", a_call_s_end_is_taken_while_short),
    ("an_expiry_is_taken_while_short", an_expiry_is_taken_while_short),
    (
        "a_resend_while_short_is_refused_then_answered_as_a_repeat",
        a_resend_while_short_is_refused_then_answered_as_a_repeat,
    ),
];
