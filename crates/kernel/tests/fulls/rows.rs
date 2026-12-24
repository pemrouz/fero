//! The refusal's rows (HEAL 2.11, "As built in the kernel"): a thread's
//! [`Space`] alone, then one group judging each kind of write and a call's
//! take at each level, and once it is freed; the level Node gives a group
//! of `#sessions`, and the wait `disk-full` names.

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

/// Before any post a space has room, whatever its reserve and room: slice
/// 1 posts none, so it changes nothing.
fn space_with_nothing_posted_has_room() -> Result<(), String> {
    let s = space();
    same("level", s.level(), Level::Room)?;
    same("free", s.free(), None)?;
    same("threshold", s.threshold(), THRESHOLD)
}

/// Free space below the reserve plus the snapshot room is low, and the
/// post says the level changed.
fn space_below_the_threshold_is_low() -> Result<(), String> {
    let mut s = space();
    same("told", s.post(THRESHOLD - 1, 0), true)?;
    same("level", s.level(), Level::Low)?;
    same("free", s.free(), Some(THRESHOLD - 1))
}

/// Exactly at the threshold is short, not low; one byte under is low.
fn space_exactly_at_the_threshold_is_short_not_low() -> Result<(), String> {
    let mut s = space();
    same("told at it", s.post(THRESHOLD, 0), true)?;
    same("level at it", s.level(), Level::Short)?;
    same("told past it", s.post(THRESHOLD + 1, 0), false)?;
    same("told under it", s.post(THRESHOLD - 1, 0), true)?;
    same("level under it", s.level(), Level::Low)
}

/// Free space below the threshold plus the small room is short; exactly
/// at that line it has room.
fn space_below_the_small_room_is_short() -> Result<(), String> {
    let mut s = space();
    same("told at the line", s.post(THRESHOLD + SMALL, 0), false)?;
    same("level at the line", s.level(), Level::Room)?;
    same("told under it", s.post(THRESHOLD + SMALL - 1, 0), true)?;
    same("level under it", s.level(), Level::Short)?;
    same("free", s.free(), Some(THRESHOLD + SMALL - 1))
}

/// Low goes only at the threshold plus the band, 1 MiB, and then to short,
/// not to room: at the threshold, and one byte under the band, it stays.
fn space_low_goes_only_past_the_band() -> Result<(), String> {
    let mut s = space();
    same("told under it", s.post(THRESHOLD - 1, 0), true)?;
    same("told at it", s.post(THRESHOLD, 0), false)?;
    same("low at it", s.level(), Level::Low)?;
    same("told a byte under the band", s.post(THRESHOLD + BAND - 1, 0), false)?;
    same("low a byte under the band", s.level(), Level::Low)?;
    same("told at the band", s.post(THRESHOLD + BAND, 0), true)?;
    same("short at the band", s.level(), Level::Short)?;
    same("told at the threshold, not low", s.post(THRESHOLD, 0), false)?;
    same("short at the threshold", s.level(), Level::Short)
}

/// Short goes only at its line plus the band: at the line, and one byte
/// under the band, it stays.
fn space_short_goes_only_past_the_band() -> Result<(), String> {
    let line = THRESHOLD + SMALL;
    let mut s = space();
    same("told under it", s.post(line - 1, 0), true)?;
    same("told at it", s.post(line, 0), false)?;
    same("short at it", s.level(), Level::Short)?;
    same("told a byte under the band", s.post(line + BAND - 1, 0), false)?;
    same("short a byte under the band", s.level(), Level::Short)?;
    same("told at the band", s.post(line + BAND, 0), true)?;
    same("room at the band", s.level(), Level::Room)?;
    same("told at the line, not short", s.post(line, 0), false)?;
    same("room at the line", s.level(), Level::Room)
}

/// As free space falls a thread is short before it is low; as it rises,
/// low goes before short. One post across both lines changes the level
/// once, either way.
fn space_falls_short_before_low_and_rises_low_before_short() -> Result<(), String> {
    let mut s = space();
    let posts = [
        THRESHOLD * 2,
        THRESHOLD + SMALL - 1,
        THRESHOLD - 1,
        THRESHOLD + BAND,
        THRESHOLD + SMALL + BAND,
        0,
        THRESHOLD * 2,
    ];
    let (told, levels): (Vec<bool>, Vec<Level>) = posts.iter().map(|&f| (s.post(f, 0), s.level())).unzip();
    same("told", told, vec![false, true, true, true, true, true, true])?;
    use Level::{Low, Room, Short};
    same("levels", levels, vec![Room, Short, Low, Short, Room, Low, Room])
}

/// Free space that moves about a line by less than the band changes the
/// level once, not at each post, so a follower's full flag holds still.
fn space_moving_about_a_line_changes_the_level_once() -> Result<(), String> {
    let mut s = space();
    let posts = [THRESHOLD + 10, THRESHOLD - 10, THRESHOLD + 10, THRESHOLD - 10, THRESHOLD + BAND / 2, THRESHOLD];
    let told: Vec<bool> = posts.iter().map(|&f| s.post(f, 0)).collect();
    same("told about the threshold", told, vec![true, true, false, false, false, false])?;
    same("low at the end", s.level(), Level::Low)?;
    let line = THRESHOLD + SMALL;
    let mut s = space();
    let posts = [line + 10, line - 10, line + 10, line - 10, line + BAND / 2, line];
    let told: Vec<bool> = posts.iter().map(|&f| s.post(f, 0)).collect();
    same("told about the small room", told, vec![false, true, false, false, false, false])?;
    same("short at the end", s.level(), Level::Short)
}

/// Each change of the level is told once, a post that changes nothing
/// told as none.
fn space_tells_each_change_of_level_once() -> Result<(), String> {
    let mut s = space();
    let posts = [
        THRESHOLD / 2,
        THRESHOLD / 3,
        THRESHOLD * 2,
        THRESHOLD * 3,
        0,
        0,
        THRESHOLD,
        THRESHOLD + BAND,
        THRESHOLD + SMALL + BAND,
    ];
    let told: Vec<bool> = posts.iter().map(|&f| s.post(f, 0)).collect();
    same("told", told, vec![true, false, true, false, true, false, false, true, true])?;
    same("room at the end", s.level(), Level::Room)
}

/// A new reserve or snapshot room judges the last post again, and says
/// whether the level changed; each level goes past the band of its new
/// line.
fn space_follows_a_new_reserve_or_room() -> Result<(), String> {
    let mut s = space();
    s.post(THRESHOLD + 10, 0);
    same("short", s.level(), Level::Short)?;
    same("a room 10 bytes larger", s.room(ROOM + 10), false)?;
    same("short at the threshold", s.level(), Level::Short)?;
    same("a room 11 bytes larger", s.room(ROOM + 11), true)?;
    same("low", s.level(), Level::Low)?;
    same("a smaller reserve", s.reserve(RESERVE - 1), false)?;
    same("low within the band", s.level(), Level::Low)?;
    same("a smaller room", s.room(ROOM + 10 - BAND), true)?;
    same("short again", s.level(), Level::Short)?;
    same("the threshold", s.threshold(), THRESHOLD + 10 - BAND - 1)?;
    same("a room smaller still", s.room(ROOM + 10 - BAND - SMALL), true)?;
    same("room", s.level(), Level::Room)
}

/// A reserve and room that pass `u64` make the threshold `u64::MAX`, never
/// a wrapped small one.
fn space_threshold_saturates() -> Result<(), String> {
    let mut s = Space::new();
    s.reserve(u64::MAX - 5);
    s.room(10);
    same("threshold", s.threshold(), u64::MAX)?;
    s.post(u64::MAX - 1, 0);
    same("low under it", s.level(), Level::Low)?;
    s.post(u64::MAX, 0);
    same("room at it, the lines and the band saturated too", s.level(), Level::Room)
}

/// Each row handed `io` counts against the free space at once, between
/// two posts: the rows taken past the last post make space short, then
/// low, with no post at all.
fn space_counts_each_row_handed_between_two_posts() -> Result<(), String> {
    let line = THRESHOLD + SMALL;
    let mut s = space();
    s.post(line + 3 * BAND, 0);
    same("a row of 1 MiB", s.spent(BAND), false)?;
    same("free less it", s.free(), Some(line + 2 * BAND))?;
    same("a row of 2 MiB, to the line", s.spent(2 * BAND), false)?;
    same("room at it", s.level(), Level::Room)?;
    same("one byte more", s.spent(1), true)?;
    same("short", s.level(), Level::Short)?;
    same("to the threshold", s.spent(SMALL - 1), false)?;
    same("one byte more again", s.spent(1), true)?;
    same("low", s.level(), Level::Low)?;
    same("free", s.free(), Some(THRESHOLD - 1))
}

/// A post holds only the rows `io` wrote before it read the free space:
/// the rows handed since, still queued, count on. Freed space comes back
/// past the band only once the rows left are written.
fn space_a_post_holds_only_the_rows_written_before_it() -> Result<(), String> {
    let line = THRESHOLD + SMALL;
    let mut s = space();
    s.post(line + 2 * BAND, 0);
    same("3 MiB handed", s.spent(3 * BAND), true)?;
    // io wrote 1 MiB of them before its read: the disk lost that MiB.
    same("1 MiB written", s.post(line + BAND, BAND), false)?;
    same("free less the 2 MiB queued", s.free(), Some(line - BAND))?;
    // A trim freed 4 MiB as io wrote the rest.
    same("freed, the rest written", s.post(line + 3 * BAND, 2 * BAND), true)?;
    same("free", s.free(), Some(line + 3 * BAND))?;
    same("written more than was handed", s.post(line, 7 * BAND), false)?;
    same("free at the line", s.free(), Some(line))
}

/// Rows handed before the first post count once it comes; with nothing
/// posted the space always has room, whatever is handed.
fn space_rows_before_the_first_post_count_from_it() -> Result<(), String> {
    let line = THRESHOLD + SMALL;
    let mut s = space();
    same("handed with nothing posted", s.spent(u64::MAX), false)?;
    same("free", s.free(), None)?;
    let mut s = space();
    s.spent(BAND);
    same("posted past the line by less", s.post(line + BAND - 1, 0), true)?;
    same("free", s.free(), Some(line - 1))
}

// --- One group --------------------------------------------------------

/// A group told nothing, as slice 1's never is: every kind of write is
/// judged as before, none refused `disk-full`.
fn a_group_never_told_short_takes_every_kind() -> Result<(), String> {
    let mut j = ready();
    let s = space();
    j.level(s.level());
    for it in KINDS {
        let (now, _, sent) = one(&mut j, it);
        not_refused(&format!("{it:?} at once"), &now)?;
        not_refused(&format!("{it:?} at the commit"), &sent)?;
    }
    Ok(())
}

/// While short, and while low, each data write is refused `disk-full` at
/// once, to its own ask, and leaves no record and no answer waiting.
fn each_data_write_is_refused_at_both_levels() -> Result<(), String> {
    for level in [Level::Short, Level::Low] {
        for it in KINDS.iter().filter(|it| it.data()) {
            let mut j = ready();
            j.level(level);
            let (number, now) = j.ask(it);
            refused(&format!("{level:?}: {it:?}"), &now, 1, number)?;
            same(&format!("{level:?}: {it:?}: records"), j.records(), 0)?;
            same(&format!("{level:?}: {it:?}: waiting"), j.waiting(), Vec::new())?;
        }
    }
    Ok(())
}

/// At either level, each write that is not data (a remove of a row, of a
/// field, guarded, marked, of a room, and a bare mark) is judged as a
/// group with room judges it: the same answers, records and rows.
fn each_remove_and_bare_mark_is_taken_at_any_level() -> Result<(), String> {
    for level in [Level::Short, Level::Low] {
        for it in KINDS.iter().filter(|it| !it.data()) {
            let (mut short, mut plain) = (ready(), ready());
            short.level(level);
            let what = format!("{level:?}: {it:?}");
            let a = one(&mut short, it);
            let b = one(&mut plain, it);
            same(&format!("{what}: answers, records, commit"), a.clone(), b)?;
            hold(a.1 > 0, &format!("{what}: took no record"))?;
            same(&format!("{what}: rows"), short.rows(), plain.rows())?;
            same(&format!("{what}: log end"), short.end(), plain.end())?;
        }
    }
    Ok(())
}

/// A refused write changes nothing at the log end, and its stream's mark
/// does not move: the same number sent again once space is freed is taken
/// as new, not answered as a repeat.
fn a_refused_write_changes_nothing() -> Result<(), String> {
    let mut j = ready();
    let (end, rows) = (j.end(), j.rows());
    j.level(Level::Short);
    let number = j.next;
    let now = j.ask_as(&It::Set("s", 1), number);
    refused("the set", &now, 1, number)?;
    same("log end", j.end(), end)?;
    same("rows", j.rows(), rows)?;
    j.level(Level::Room);
    let again = j.ask_as(&It::Set("s", 1), number);
    same("sent again", again, Vec::new())?;
    same("records", j.records(), 1)?;
    let (_, sent) = j.through();
    same("its answer at the commit", codes(&sent), vec![0])
}

/// Freed past the short line's band, the next data write is taken at
/// once, with no other step; freed past low's band alone, it is still
/// refused, the thread short.
fn a_write_is_taken_again_once_freed() -> Result<(), String> {
    let mut j = ready();
    let mut s = space();
    if s.post(THRESHOLD - 1, 0) {
        j.level(s.level());
    }
    let (n, now) = j.ask(&It::Set("s", 1));
    refused("while low", &now, 1, n)?;
    if s.post(THRESHOLD + BAND, 0) {
        j.level(s.level());
    }
    let (n, now) = j.ask(&It::Set("s", 1));
    refused("short again", &now, 1, n)?;
    if s.post(THRESHOLD + SMALL + BAND, 0) {
        j.level(s.level());
    }
    let (_, now) = j.ask(&It::Set("s", 1));
    same("freed", now, Vec::new())?;
    same("records", j.records(), 1)
}

/// Free space exactly at the threshold plus the small room takes a write;
/// one byte under refuses it.
fn a_write_at_exactly_the_short_line_is_taken() -> Result<(), String> {
    let mut j = ready();
    let mut s = space();
    s.post(THRESHOLD + SMALL, 0);
    j.level(s.level());
    let (_, now) = j.ask(&It::Set("s", 1));
    same("at the line", now, Vec::new())?;
    s.post(THRESHOLD + SMALL - 1, 0);
    j.level(s.level());
    let (n, now) = j.ask(&It::Set("s", 2));
    refused("one byte under", &now, 1, n)
}

/// The rows a group takes between two posts stop once they reach the
/// short line, with the snapshot room of an empty resource (64 KiB): each
/// batch sealed is handed `io` and counted, and past the line the group
/// takes only the one batch that crossed it.
fn the_rows_taken_between_two_posts_stop_at_the_short_line() -> Result<(), String> {
    const MARGIN: u64 = 16 << 10;
    const NAMES: [&str; 16] =
        ["l0", "l1", "l2", "l3", "l4", "l5", "l6", "l7", "l8", "l9", "la", "lb", "lc", "ld", "le", "lf"];
    let mut j = ready();
    let mut s = Space::new();
    s.reserve(RESERVE);
    s.room(64 << 10);
    s.post(RESERVE + (64 << 10) + SMALL + MARGIN, 0);
    j.level(s.level());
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
            j.level(s.level());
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
    j.level(Level::Short);
    let (b, now) = j.ask(&It::Set("b", 2));
    refused("b", &now, 1, b)?;
    let (ra, now) = j.ask(&It::Remove("r1"));
    same("the remove", now, Vec::new())?;
    j.level(Level::Room);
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
    j.level(Level::Short);
    let (b, now) = j.ask(&It::Set("b", 2));
    refused("b while short", &now, 1, b)?;
    j.ask(&It::Remove("a"));
    same("records while short", j.records(), 1)?;
    let (_, sent) = j.through();
    same("the short batch's answers", codes(&sent), vec![0])?;
    let (_, now) = j.ask(&It::Set("b", 2));
    refused("b still short", &now, 1, j.next - 1)?;
    j.level(Level::Room);
    let (_, now) = j.ask(&It::Set("b", 2));
    same("b freed", now, Vec::new())?;
    let (_, sent) = j.through();
    same("the freed batch's answers", codes(&sent), vec![0])
}

/// A batch of removes alone is taken while short, as a group never short
/// takes it.
fn a_batch_of_removes_is_taken_while_short() -> Result<(), String> {
    let (mut short, mut plain) = (ready(), ready());
    short.level(Level::Short);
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
    j.level(Level::Short);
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
    j.level(Level::Low);
    let (n, now) = j.batch(&[It::Remove("r1"), It::Unset("o", "f"), It::Field("o", "q", 1)]);
    refused("the batch", &now, 1, n)?;
    same("records", j.records(), 0)
}

/// A room's set is data and refused; its remove is taken.
fn a_room_set_is_refused_and_its_remove_taken() -> Result<(), String> {
    let mut j = ready();
    j.level(Level::Short);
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
    j.level(Level::Short);
    let (n, now) = j.ask(&It::MarkedSet("d3", 1));
    refused("the marked set", &now, 1, n)?;
    let (_, now) = j.ask(&It::MarkedRemove("d2"));
    not_refused("the marked remove", &now)?;
    let (_, now) = j.ask(&It::Bare(1));
    not_refused("the bare mark", &now)?;
    same("records", j.records(), 2)
}

/// A call is taken while short: its take record holds no change, and the
/// call goes up at the next take, as with room.
fn a_call_is_taken_while_short() -> Result<(), String> {
    let mut j = ready();
    j.level(Level::Short);
    let (call, now) = j.call("c");
    same("at once", now, Vec::new())?;
    same("records", j.records(), 1)?;
    j.through();
    j.step(Input::Take);
    same("up", j.fx.calls.iter().map(|c| (c.reply.link, c.reply.ask)).collect::<Vec<_>>(), vec![call])
}

/// Once low, a call's take is refused `disk-full` at once, to the call's
/// own token, as a data write is: no record, no answer waiting, nothing at
/// the log end, and nothing goes up.
fn a_call_is_refused_once_low() -> Result<(), String> {
    let mut j = ready();
    let end = j.end();
    j.level(Level::Low);
    let ((link, number), now) = j.call("c");
    refused("the call", &now, link, number)?;
    same("records", j.records(), 0)?;
    same("waiting", j.waiting(), Vec::new())?;
    same("log end", j.end(), end)?;
    j.through();
    j.step(Input::Take);
    same("up", j.fx.calls.len(), 0)
}

/// A call refused while low is taken when it comes again once free space
/// is past low's band, short: its stream's mark did not move, so the same
/// number is taken as new.
fn a_call_refused_once_low_is_taken_again_once_freed() -> Result<(), String> {
    let mut j = ready();
    let mut s = space();
    if s.post(THRESHOLD - 1, 0) {
        j.level(s.level());
    }
    let ((link, number), now) = j.call("c");
    refused("while low", &now, link, number)?;
    if s.post(THRESHOLD + BAND, 0) {
        j.level(s.level());
    }
    same("short", s.level(), Level::Short)?;
    let now = j.call_as("c", number);
    same("sent again, short", now, Vec::new())?;
    same("records", j.records(), 1)?;
    j.through();
    j.step(Input::Take);
    same("up", j.fx.calls.iter().map(|c| (c.reply.link, c.reply.ask)).collect::<Vec<_>>(), vec![(link, number)])
}

/// The call's refusal comes before the stream check, as a data write's
/// does: a resend of a call already taken is refused while low, and
/// answered as the repeat it is once there is room.
fn a_call_resent_while_low_is_refused_then_answered_as_a_repeat() -> Result<(), String> {
    let mut j = ready();
    let (link, number) = j.running("c");
    j.level(Level::Low);
    let now = j.call_as("c", number);
    refused("the resend while low", &now, link, number)?;
    j.level(Level::Room);
    let mut answered = j.call_as("c", number);
    answered.extend(j.waiting());
    hold(!answered.is_empty() && answered.iter().all(|a| a.3 != DISK_FULL), &format!("a repeat: {answered:?}"))?;
    same("no take record", j.records(), 0)
}

/// While low, a call taken before runs on and ends: its end is answered
/// with its value and its hand-in's removes are taken; its sets are
/// refused, as any data write is.
fn a_call_s_end_and_its_removes_are_taken_while_low() -> Result<(), String> {
    let mut j = ready();
    let call = j.running("c");
    j.level(Level::Low);
    let value = enc(&Value::Int(7));
    let changes = [(1, It::Remove("r1")), (2, It::Set("h", 1)), (3, It::Unset("o", "f"))];
    let (now, numbers) = j.hand_ending(call, &changes, false, &Outcome::Ended(&value));
    same("the set refused", (codes(&now), numbers), (vec![DISK_FULL], vec![2]))?;
    same("the removes taken", j.records(), 2)?;
    j.through();
    same("the end at the commit", j.ended.clone(), vec![((call.0, call.1, 0, 0, None, None), value)])
}

/// At either level, a hand-in's data changes are refused `disk-full` to
/// the call, each by its number in the run, and its removes are taken.
fn a_hand_in_s_sets_are_refused_and_its_removes_taken() -> Result<(), String> {
    for level in [Level::Short, Level::Low] {
        let mut j = ready();
        let call = j.running("c");
        j.level(level);
        let (now, numbers) =
            j.hand(call, &[(1, It::Set("h", 1)), (2, It::Remove("r1")), (3, It::Field("o", "q", 1))], false);
        same(&format!("{level:?}: the refusals"), now, vec![(call.0, call.1, 0, DISK_FULL, None, None); 2])?;
        same(&format!("{level:?}: their numbers"), numbers, vec![1, 3])?;
        same(&format!("{level:?}: records"), j.records(), 1)?;
    }
    Ok(())
}

/// At either level, a hand-in taken whole that holds one data change is
/// refused whole, at once, at its first change; nothing of it is taken.
fn a_whole_hand_in_with_a_set_is_refused_whole() -> Result<(), String> {
    for level in [Level::Short, Level::Low] {
        let mut j = ready();
        let call = j.running("c");
        let rows = j.rows();
        j.level(level);
        let (now, numbers) = j.hand(call, &[(1, It::Remove("r1")), (2, It::Set("h", 1))], true);
        same(&format!("{level:?}: the refusal"), now, vec![(call.0, call.1, 0, DISK_FULL, None, None)])?;
        same(&format!("{level:?}: answered at its first change"), numbers, vec![1])?;
        same(&format!("{level:?}: records"), j.records(), 0)?;
        j.through();
        same(&format!("{level:?}: rows"), j.rows(), rows)?;
    }
    Ok(())
}

/// A whole hand-in's `disk-full` goes at once, as a split one's does, even
/// while an earlier write waits at the log end for its commit: it waits on
/// nothing (HEAL 2.11).
fn a_whole_hand_in_s_refusal_goes_at_once_behind_a_write_waiting() -> Result<(), String> {
    let mut j = ready();
    let call = j.running("c");
    let (_, now) = j.ask(&It::Set("x", 1));
    same("an earlier set taken", now, Vec::new())?;
    j.level(Level::Short);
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
    j.level(Level::Short);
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
    j.level(Level::Short);
    let number = j.next;
    let now = j.ask_copy(&It::Set("s", 1), number, 2);
    same("the refusal", now, vec![(1, number, 2, DISK_FULL, None, None)])?;
    let now = j.ask_copy(&It::Set("s", 1), number, 0);
    same("a first send's", now, vec![(1, number, 0, DISK_FULL, None, None)])
}

/// A hand-in taken whole of removes alone is taken at either level.
fn a_whole_hand_in_of_removes_is_taken_at_any_level() -> Result<(), String> {
    for level in [Level::Short, Level::Low] {
        let mut j = ready();
        let call = j.running("c");
        j.level(level);
        let (now, _) = j.hand(call, &[(1, It::Remove("r1")), (2, It::Unset("o", "f"))], true);
        not_refused(&format!("{level:?}: at once"), &now)?;
        same(&format!("{level:?}: records"), j.records(), 2)?;
    }
    Ok(())
}

/// A call's end is taken while short: the call is answered with its
/// value, not refused.
fn a_call_s_end_is_taken_while_short() -> Result<(), String> {
    let mut j = ready();
    let call = j.running("c");
    j.level(Level::Short);
    let value = enc(&Value::Int(7));
    let (now, _) = j.hand_ending(call, &[(1, It::Remove("r1"))], false, &Outcome::Ended(&value));
    same("at once", now, Vec::new())?;
    j.through();
    same("the end at the commit", j.ended.clone(), vec![((call.0, call.1, 0, 0, None, None), value)])
}

/// The cap's check comes before the full disk's (HEAL 2.11): low, with the
/// open batch full, a call's take stops the step for the seal and takes
/// nothing; with the batch before waiting for its place it is refused
/// `retry`, the cap's answer, not `disk-full`.
fn a_call_at_the_cap_gets_the_cap_s_answer_while_low() -> Result<(), String> {
    let mut j = ready();
    j.fill();
    j.level(Level::Low);
    let records = j.records();
    let ((link, number), now) = j.call("c");
    same("the batch full: the call", (now, j.fx.full), (Vec::new(), Some(0)))?;
    same("records", j.records(), records)?;
    hold(!j.seal().is_empty(), "the batch sealed, waiting for its place")?;
    j.fill();
    j.level(Level::Low);
    let now = j.call_as("c", number);
    same("the batch before waiting: the call", now, vec![(link, number, 0, RETRY, None, None)])
}

/// So does a data write's, at both levels: the open batch full, it stops
/// the step; the batch before waiting, it is refused `retry`.
fn a_data_write_at_the_cap_gets_the_cap_s_answer_at_both_levels() -> Result<(), String> {
    for level in [Level::Short, Level::Low] {
        let mut j = ready();
        j.fill();
        j.level(level);
        let (_, now) = j.ask(&It::Set("s", 1));
        same(&format!("{level:?}: the batch full: the set"), (now, j.fx.full), (Vec::new(), Some(0)))?;
        hold(!j.seal().is_empty(), "the batch sealed, waiting for its place")?;
        j.fill();
        j.level(level);
        let (n, now) = j.ask(&It::Set("s", 1));
        same(&format!("{level:?}: the batch before waiting: the set"), now, vec![(1, n, 0, RETRY, None, None)])?;
    }
    Ok(())
}

/// A row's ttl ends at either level: the seal's expiry record is taken.
fn an_expiry_is_taken_at_any_level() -> Result<(), String> {
    for level in [Level::Short, Level::Low] {
        let mut j = ready();
        j.ask(&It::Ttl("t", 1, 1_000));
        let at = j.clock;
        j.through();
        j.level(level);
        let data = j.seal_at(at + 5_000);
        hold(!data.is_empty(), &format!("{level:?}: the expiry sealed"))?;
        j.land(data);
        hold(j.rows().iter().all(|(k, _)| !k.ends_with(b"t")), &format!("{level:?}: the row is gone"))?;
    }
    Ok(())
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
    j.level(Level::Short);
    let now = j.ask_as(&It::Set("s", 1), n);
    refused("the resend while short", &now, 1, n)?;
    j.level(Level::Room);
    let now = j.ask_as(&It::Set("s", 1), n);
    let mut answered = now;
    answered.extend(j.waiting());
    same("the repeat", answered.iter().map(|a| (a.3, a.4)).collect::<Vec<_>>(), vec![(0, version)])
}

// --- `#sessions` and the wait ----------------------------------------

/// Node sets a group of `#sessions` low alone, never short (HEAL 2.11):
/// the level Node gives it has room while its thread is short, so a renew,
/// a whole-row set, is taken; once low it is low, and the renew refused.
fn a_sessions_group_is_set_low_alone() -> Result<(), String> {
    let levels = [Level::Room, Level::Short, Level::Low].map(Level::sessions);
    same("each level's", levels, [Level::Room, Level::Room, Level::Low])?;
    let mut j = ready();
    let mut s = space();
    s.post(THRESHOLD + SMALL - 1, 0);
    same("the thread", s.level(), Level::Short)?;
    j.level(s.level().sessions());
    let (_, now) = j.ask(&It::Set("session", 1));
    same("a renew while short", now, Vec::new())?;
    s.post(THRESHOLD - 1, 0);
    j.level(s.level().sessions());
    let (n, now) = j.ask(&It::Set("session", 2));
    refused("a renew once low", &now, 1, n)
}

/// `disk-full`'s answer names a wait of 1,000 ms (HEAL 2.11; SHAPES 7.5
/// field 6), which the client waits in full; every other code's is none,
/// as Node writes `retry`'s, so field 6 holds 0 where it is carried.
fn disk_full_names_a_wait_of_a_second() -> Result<(), String> {
    same("disk-full's", kernel::full::retry_after(DISK_FULL), Some(WAIT_MS))?;
    same("the constant", kernel::full::AGAIN_MS, WAIT_MS)?;
    let others: Vec<u8> = (0..=u8::MAX).filter(|&c| c != DISK_FULL && kernel::full::retry_after(c).is_some()).collect();
    same("the codes with a wait but disk-full", others, Vec::new())
}

pub const ROWS: &[(&str, Row)] = &[
    ("space_with_nothing_posted_has_room", space_with_nothing_posted_has_room),
    ("space_below_the_threshold_is_low", space_below_the_threshold_is_low),
    ("space_exactly_at_the_threshold_is_short_not_low", space_exactly_at_the_threshold_is_short_not_low),
    ("space_below_the_small_room_is_short", space_below_the_small_room_is_short),
    ("space_low_goes_only_past_the_band", space_low_goes_only_past_the_band),
    ("space_short_goes_only_past_the_band", space_short_goes_only_past_the_band),
    (
        "space_falls_short_before_low_and_rises_low_before_short",
        space_falls_short_before_low_and_rises_low_before_short,
    ),
    ("space_moving_about_a_line_changes_the_level_once", space_moving_about_a_line_changes_the_level_once),
    ("space_tells_each_change_of_level_once", space_tells_each_change_of_level_once),
    ("space_follows_a_new_reserve_or_room", space_follows_a_new_reserve_or_room),
    ("space_threshold_saturates", space_threshold_saturates),
    ("space_counts_each_row_handed_between_two_posts", space_counts_each_row_handed_between_two_posts),
    ("space_a_post_holds_only_the_rows_written_before_it", space_a_post_holds_only_the_rows_written_before_it),
    ("space_rows_before_the_first_post_count_from_it", space_rows_before_the_first_post_count_from_it),
    ("a_group_never_told_short_takes_every_kind", a_group_never_told_short_takes_every_kind),
    ("each_data_write_is_refused_at_both_levels", each_data_write_is_refused_at_both_levels),
    ("each_remove_and_bare_mark_is_taken_at_any_level", each_remove_and_bare_mark_is_taken_at_any_level),
    ("a_refused_write_changes_nothing", a_refused_write_changes_nothing),
    ("a_write_is_taken_again_once_freed", a_write_is_taken_again_once_freed),
    ("a_write_at_exactly_the_short_line_is_taken", a_write_at_exactly_the_short_line_is_taken),
    (
        "the_rows_taken_between_two_posts_stop_at_the_short_line",
        the_rows_taken_between_two_posts_stop_at_the_short_line,
    ),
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
    ("a_call_is_refused_once_low", a_call_is_refused_once_low),
    ("a_call_refused_once_low_is_taken_again_once_freed", a_call_refused_once_low_is_taken_again_once_freed),
    (
        "a_call_resent_while_low_is_refused_then_answered_as_a_repeat",
        a_call_resent_while_low_is_refused_then_answered_as_a_repeat,
    ),
    ("a_call_s_end_and_its_removes_are_taken_while_low", a_call_s_end_and_its_removes_are_taken_while_low),
    ("a_hand_in_s_sets_are_refused_and_its_removes_taken", a_hand_in_s_sets_are_refused_and_its_removes_taken),
    ("a_whole_hand_in_with_a_set_is_refused_whole", a_whole_hand_in_with_a_set_is_refused_whole),
    (
        "a_whole_hand_in_s_refusal_goes_at_once_behind_a_write_waiting",
        a_whole_hand_in_s_refusal_goes_at_once_behind_a_write_waiting,
    ),
    ("a_whole_hand_in_of_removes_is_taken_at_any_level", a_whole_hand_in_of_removes_is_taken_at_any_level),
    (
        "a_whole_hand_in_across_partitions_is_refused_cross_partition_while_short",
        a_whole_hand_in_across_partitions_is_refused_cross_partition_while_short,
    ),
    ("a_later_copy_refused_while_short_names_its_copy", a_later_copy_refused_while_short_names_its_copy),
    ("a_call_s_end_is_taken_while_short", a_call_s_end_is_taken_while_short),
    ("a_call_at_the_cap_gets_the_cap_s_answer_while_low", a_call_at_the_cap_gets_the_cap_s_answer_while_low),
    (
        "a_data_write_at_the_cap_gets_the_cap_s_answer_at_both_levels",
        a_data_write_at_the_cap_gets_the_cap_s_answer_at_both_levels,
    ),
    ("an_expiry_is_taken_at_any_level", an_expiry_is_taken_at_any_level),
    (
        "a_resend_while_short_is_refused_then_answered_as_a_repeat",
        a_resend_while_short_is_refused_then_answered_as_a_repeat,
    ),
    ("a_sessions_group_is_set_low_alone", a_sessions_group_is_set_low_alone),
    ("disk_full_names_a_wait_of_a_second", disk_full_names_a_wait_of_a_second),
];
