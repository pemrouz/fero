//! L2's rows the test world found (spec/LOG.md, the build's step 7): a
//! log reader over a link whose walk meets a cut, an empty entry, a batch
//! applied while it walks, or an end at the last entry the log feeds.

use flow::Dials;
use wire::change::{put_steps, Step};
use wire::flow::{Start, Until, EXPIRED, RETRY};
use wire::num::{len64, put_u64, put_varint};
use wire::Version;

use super::log::{check, field_log, field_rows, got, logged, model, reader, rec_at, serve, serve_with};
use super::*;

/// The rows, beside `log.rs`'s in tests/plants.rs.
pub const ROWS: Table = &[
    ("a_time_search_reads_an_empty_entry_as_the_next", a_time_search_reads_an_empty_entry_as_the_next),
    ("a_row_reader_past_the_cut_in_its_slot_reads_on", a_row_reader_past_the_cut_in_its_slot_reads_on),
    ("a_walk_that_meets_a_cut_ends_expired", a_walk_that_meets_a_cut_ends_expired),
    ("a_found_start_is_placed_as_at_the_call", a_found_start_is_placed_as_at_the_call),
    ("an_end_at_the_logs_last_entry_ends_the_reader", an_end_at_the_logs_last_entry_ends_the_reader),
    ("a_time_past_a_cut_is_never_skipped_ahead", a_time_past_a_cut_is_never_skipped_ahead),
    ("a_start_below_a_row_is_fed_the_value_before_it", a_start_below_a_row_is_fed_the_value_before_it),
    ("a_version_past_the_fold_waits_for_it", a_version_past_the_fold_waits_for_it),
];

/// A time's search below the ring meets Raft's own entries, which have no
/// time: each reads as the entry after it, so the search finds the first
/// batch stamped after the time wherever the empty entries lie
/// (`log-reader.4`). The model's log with the entry at `gap` empty: red
/// when an empty entry reads as past the time, which starts the reader
/// at it with batches stamped before the time after it.
fn a_time_search_reads_an_empty_entry_as_the_next() -> Result<(), String> {
    let u1 = (&["u1"][..], &[][..]);
    for (gap, time, first) in [(10, 13, 8), (12, 13, 8), (14, 12, 7), (19, 15, 9)] {
        let mut l = links_with(Dials { ring_cap: 1, ..Dials::default() });
        load(&mut l, &[(slot("u1"), 0), (slot("u2"), 0)]);
        let mut log = Vec::new();
        for i in 1..=20u64 {
            let key = if i % 2 == 1 { "u1" } else { "u2" };
            let b = if i == gap { Vec::new() } else { batch(&[rec(i.div_ceil(2), key, 0)], T + i) };
            apply_at(&mut l, &b, i);
            log.push((i, b));
        }
        let fx = reader(&mut l, 1, u1, Start::Time(T + time), Until::Never, &[]);
        let (seqs, _, end) = got(&serve(&mut l, &fx, &log, &[], 2)?, 1);
        let want: Vec<u64> = (first..=10).filter(|&q| gap % 2 == 0 || q != gap.div_ceil(2)).collect();
        check(
            seqs == want && end.is_none(),
            &format!("empty at {gap}, time {time}: got {seqs:?} then {end:?}, want {want:?}"),
        )?;
    }
    Ok(())
}

/// A row's reader from a place below the ring reads its own slot alone,
/// so a cut that lies above its place only in another slot loses it
/// nothing: it reads on from its place. Below the cut in its own slot, it
/// ends `expired`. Red when every slot of the cut is held to its place.
fn a_row_reader_past_the_cut_in_its_slot_reads_on() -> Result<(), String> {
    let u1 = (&["u1"][..], &[][..]);
    // The log from index 7: u1's and u2's sequences 1 to 3 are cut.
    let cut = [(slot("u1"), 3), (slot("u2"), 3)];
    for (from, want) in [(3, Some(4)), (5, Some(6)), (2, None)] {
        let (mut l, log) = model(20, 1);
        let fx = reader(&mut l, 1, u1, Start::Place, Until::Never, &[(slot("u1"), from)]);
        let (seqs, _, end) = got(&serve(&mut l, &fx, &log[6..], &cut, 2)?, 1);
        let ok = match want {
            Some(first) => seqs == (first..=10).collect::<Vec<_>>() && end.is_none(),
            None => seqs.is_empty() && end == Some(EXPIRED),
        };
        check(ok, &format!("from {from}: got {seqs:?} then {end:?}, want from {want:?}"))?;
    }
    Ok(())
}

/// A walk that meets the log's start: below a row, for the lens's whole
/// value from a place before now, it ends `expired` where the log was cut
/// in the reader's slot, since the value is gone, whether the place lies
/// below the cut or only the value does; a count back too far does too.
/// Where the cut holds other slots alone, both start at the log's start.
/// Red when the walk below a row starts at the log's start past a cut
/// (it skips what was cut without a word), or when a cut of another slot
/// ends a row's reader.
fn a_walk_that_meets_a_cut_ends_expired() -> Result<(), String> {
    let lens = (&["u1"][..], &["a"][..]);
    let cut = [(slot("u1"), 3), (slot("u2"), 1)];
    for (start, cursor) in [(Start::Place, 1), (Start::Place, 5)] {
        let (mut l, log) = field_log(1);
        let fx = reader(&mut l, 1, lens, start, Until::Never, &[(slot("u1"), cursor)]);
        let (seqs, _, end) = got(&serve_with(&mut l, &fx, &log[4..], &cut, 2, &field_rows())?, 1);
        check(seqs.is_empty() && end == Some(EXPIRED), &format!("from {cursor} past the cut: {seqs:?} then {end:?}"))?;
    }
    // The whole value above the cut: read as without it.
    let (mut l, log) = field_log(1);
    let fx = reader(&mut l, 1, lens, Start::Back(1), Until::Never, &[]);
    let (seqs, _, end) = got(&serve_with(&mut l, &fx, &log[4..], &cut, 2, &field_rows())?, 1);
    check(seqs == [8, 9] && end.is_none(), &format!("a count back of 1 past the cut: {seqs:?} then {end:?}"))?;
    // u2's two records alone are cut: u1's reader misses nothing.
    let recs = [rec_at(1, "u2", &[], &int(1)), rec_at(2, "u2", &[], &int(2)), rec_at(1, "u1", &[], &int(3))];
    let recs = [&recs[..], &[rec_at(2, "u1", &["a"], &int(4))]].concat();
    for (lens, start, cursor) in
        [((&["u1"][..], &[][..]), Start::Back(5), &[][..]), (lens, Start::Place, &[(slot("u1"), 0)][..])]
    {
        let (mut l, log) = logged(1, &["u1", "u2"], &recs);
        let fx = reader(&mut l, 1, lens, start, Until::Never, cursor);
        let (seqs, _, end) = got(&serve_with(&mut l, &fx, &log[2..], &[(slot("u2"), 2)], 2, &[])?, 1);
        check(seqs == [1, 2] && end.is_none(), &format!("{start:?}, u2 cut alone: {seqs:?} then {end:?}"))?;
    }
    Ok(())
}

/// A found start's `SNAP` places each slot the walk did not meet where
/// the walk began, at the call: a batch applied while the log is read is
/// past that place, so the reader takes it. u1 has no record at the
/// call; its first comes while the walk reads the log below the ring.
/// Red when the place is the slot's as the start is found: the reader
/// would be placed past u1's first record and drop it.
fn a_found_start_is_placed_as_at_the_call() -> Result<(), String> {
    let recs: Vec<Vec<u8>> = (1..=4).map(|q| rec(q, "u2", 0)).collect();
    for start in [Start::Back(3), Start::Time(T)] {
        let (mut l, mut log) = logged(1, &["u1", "u2"], &recs);
        let fx = reader(&mut l, 1, (&["u1"], &[]), start, Until::Never, &[]);
        let b = batch(&[rec(1, "u1", 0)], T + 5);
        apply_at(&mut l, &b, 5);
        log.push((5, b));
        let (seqs, snaps, end) = got(&serve(&mut l, &fx, &log, &[], 2)?, 1);
        let ok = seqs == [1] && snaps == [Some(0), Some(0)] && end.is_none();
        check(ok, &format!("{start:?}: fed {seqs:?}, the SNAPs' places {snaps:?}, {end:?}"))?;
    }
    Ok(())
}

/// A reader whose end lies at the last entry fed below the ring: it gets
/// `END` `end` and is gone once that is framed, as one ending anywhere
/// else. Red when the feed's join to the ring makes it live again after
/// its end: it would stay, out of its group, as the ring went on.
fn an_end_at_the_logs_last_entry_ends_the_reader() -> Result<(), String> {
    // u1's sequence 10 is at index 19, the last below the ring of one.
    let end = [(slot("u1"), Version::new(0, 9).unwrap())];
    for (start, cursor, first) in [(Start::Earliest, &[][..], 1), (Start::Place, &[(slot("u1"), 2)][..], 3)] {
        let (mut l, log) = model(20, 1);
        let fx = reader(&mut l, 1, (&["u1"], &[]), start, Until::Place(&end), cursor);
        let (seqs, _, code) = got(&serve(&mut l, &fx, &log, &[], 2)?, 1);
        let ok = seqs == (first..=9).collect::<Vec<_>>() && code == Some(wire::code::END) && !l.has(L1, 1);
        check(ok, &format!("{start:?}: {seqs:?} then {code:?}, still there {}", l.has(L1, 1)))?;
    }
    Ok(())
}

/// A time's search over a log cut where the reader reads: a start below
/// the cut ends `expired`, never skipped ahead to the log's first kept
/// entry (`subscribe.8`). The cut took indexes 1 to 6, u1's sequences 1
/// to 3 among them, stamped `T + index`. A search that ends at index 7,
/// the first kept, cannot tell whether the cut took a batch stamped after
/// the time, so it ends `expired` too (SURFACE 7.3 item 39); one past it
/// reads on. Red when the search starts at the first kept entry, as if
/// nothing below it counted.
fn a_time_past_a_cut_is_never_skipped_ahead() -> Result<(), String> {
    let cut = [(slot("u1"), 3), (slot("u2"), 3)];
    for (time, first) in [(2, None), (5, None), (6, None), (8, Some(5)), (13, Some(8))] {
        let (mut l, log) = model(20, 1);
        let fx = reader(&mut l, 1, (&["u1"], &[]), Start::Time(T + time), Until::Never, &[]);
        let (seqs, _, end) = got(&serve(&mut l, &fx, &log[6..], &cut, 2)?, 1);
        let ok = match first {
            Some(q) => seqs == (q..=10).collect::<Vec<_>>() && end.is_none(),
            None => seqs.is_empty() && end == Some(EXPIRED),
        };
        check(ok, &format!("time {time}: got {seqs:?} then {end:?}, want from {first:?}"))?;
    }
    Ok(())
}

/// Below a row, a found start whose own record is a remove or a value
/// from above is fed from the last whole value before it (pick 6): the
/// client folds it, and so can tell whether the start's record moved the
/// lens's value. Here the remove at 3 clears `a`, which 2 set, so the
/// reader's first entry is the remove's. A count back of 1 finds the
/// remove a commit late, a version finds it at once; both are fed 2 and
/// 3, the second `SNAP` at 2. Red when the feed begins at the start's
/// own remove: the client has no value before it and gives no entry.
fn a_start_below_a_row_is_fed_the_value_before_it() -> Result<(), String> {
    let recs = [rec_at(1, "u1", &[], &[8, 0]), rec_at(2, "u1", &["a"], &int(2)), gone(3, "u1")];
    let v3 = Start::Version(Version::new(0, 3).unwrap());
    for ring in [1 << 20, 1] {
        for start in [Start::Back(1), v3] {
            let (mut l, log) = logged(ring, &["u1"], &recs);
            let fx = reader(&mut l, 1, (&["u1"], &["a"]), start, Until::Never, &[]);
            let (seqs, snaps, end) = got(&serve(&mut l, &fx, &log, &[], 2)?, 1);
            let ok = seqs == [2, 3] && snaps == [Some(3), Some(2)] && end.is_none();
            check(ok, &format!("{start:?}, ring {ring}: fed {seqs:?}, the SNAPs' places {snaps:?}, {end:?}"))?;
        }
    }
    Ok(())
}

/// A record that removes the row `key`, at sequence `seq`.
fn gone(seq: u64, key: &str) -> Vec<u8> {
    let mut rest = vec![2u8];
    put_varint(&mut rest, seq);
    put_u64(&mut rest, 9);
    put_varint(&mut rest, seq);
    put_varint(&mut rest, seq);
    put_steps(&mut rest, &[Step::Text(key)]);
    put_steps(&mut rest, &[]);
    let mut out = Vec::new();
    put_varint(&mut out, len64(&rest));
    out.extend_from_slice(&rest);
    out
}

/// A version past what the fold has applied in its slot, as a node behind
/// the commit that gave it meets one: it ends `retry`, as a cursor past
/// the fold does (`subscribe.2`; pick 3), and once the fold has it the
/// reader starts at its commit. Red when it ends `bad-cursor`, which the
/// client tells as `bad-position` for a version a commit gave.
fn a_version_past_the_fold_waits_for_it() -> Result<(), String> {
    let (mut l, mut log) = model(20, 1 << 20);
    let v11 = Start::Version(Version::new(0, 11).map_err(|e| format!("{e:?}"))?);
    let fx = reader(&mut l, 1, (&["u1"], &[]), v11, Until::Never, &[]);
    let (seqs, _, end) = got(&serve(&mut l, &fx, &log, &[], 2)?, 1);
    check(seqs.is_empty() && end == Some(RETRY), &format!("before the fold has it: {seqs:?} then {end:?}"))?;
    let b = batch(&[rec(11, "u1", 0)], T + 21);
    apply_at(&mut l, &b, 21);
    log.push((21, b));
    let fx = reader(&mut l, 2, (&["u1"], &[]), v11, Until::Never, &[]);
    let (seqs, snaps, end) = got(&serve(&mut l, &fx, &log, &[], 2)?, 2);
    check(
        seqs == [11] && snaps == [Some(11), Some(10)] && end.is_none(),
        &format!("after: {seqs:?}, {snaps:?}, {end:?}"),
    )
}
