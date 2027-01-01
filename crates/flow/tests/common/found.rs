//! L2's rows the test world found (spec/LOG.md, the build's step 7), and
//! the review after it: a log reader over a link whose walk meets a cut,
//! an empty entry, a batch applied while it walks, or an end at the last
//! entry the log feeds; a version past the fold; a time past every batch;
//! an end that no later write passes; 'earliest' on a cut log.

use flow::Dials;
use wire::flow::{At, Start, Until, EXPIRED, RETRY};
use wire::Version;

use super::log::{
    check, drain, field_log, field_rows, gone, got, logged, model, reader, reader_from, rec_at, serve, serve_with,
};
use super::*;

/// The rows, beside `log.rs`'s in tests/plants.rs.
pub const ROWS: Table = &[
    ("a_time_search_reads_an_empty_entry_as_the_next", a_time_search_reads_an_empty_entry_as_the_next),
    ("a_row_reader_past_the_cut_in_its_slot_reads_on", a_row_reader_past_the_cut_in_its_slot_reads_on),
    ("a_walk_that_meets_a_cut_ends_expired", a_walk_that_meets_a_cut_ends_expired),
    ("a_row_reader_behind_the_ring_misses_its_own_alone", a_row_reader_behind_the_ring_misses_its_own_alone),
    ("a_found_start_is_placed_as_at_the_call", a_found_start_is_placed_as_at_the_call),
    ("an_end_at_the_logs_last_entry_ends_the_reader", an_end_at_the_logs_last_entry_ends_the_reader),
    ("a_time_past_a_cut_is_never_skipped_ahead", a_time_past_a_cut_is_never_skipped_ahead),
    ("a_start_below_a_row_is_fed_the_value_before_it", a_start_below_a_row_is_fed_the_value_before_it),
    ("a_version_past_the_fold_waits_for_it", a_version_past_the_fold_waits_for_it),
    ("a_time_past_every_batch_starts_at_now", a_time_past_every_batch_starts_at_now),
    ("a_time_over_raft_entries_alone_starts_at_now", a_time_over_raft_entries_alone_starts_at_now),
    ("a_time_below_raft_entries_at_the_top_is_found", a_time_below_raft_entries_at_the_top_is_found),
    ("an_end_no_write_passes_ends_at_once", an_end_no_write_passes_ends_at_once),
    ("earliest_on_a_cut_log_reads_from_the_cut", earliest_on_a_cut_log_reads_from_the_cut),
    ("earliest_is_told_where_the_cut_left_it", earliest_is_told_where_the_cut_left_it),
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
/// value from a place before now or before a found start, it ends
/// `expired` where the log was cut in the reader's slot, since the value
/// is gone, whether the place lies below the cut or only the value does;
/// a count back too far does too.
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
    // The whole value above the cut: read as without it. A count back of 1
    // starts at the plain value 5 from above, as the 6 after it leaves the
    // field as it was, and its whole value before it is cut.
    let v9 = Start::Version(Version::new(0, 9).map_err(|e| format!("{e:?}"))?);
    for (start, want, code) in [(v9, &[8, 9][..], None), (Start::Back(1), &[], Some(EXPIRED))] {
        let (mut l, log) = field_log(1);
        let fx = reader(&mut l, 1, lens, start, Until::Never, &[]);
        let (seqs, _, end) = got(&serve_with(&mut l, &fx, &log[4..], &cut, 2, &field_rows())?, 1);
        check(seqs == want && end == code, &format!("{start:?} past the cut: {seqs:?} then {end:?}"))?;
    }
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

/// A live reader the ring left behind asks the log from the first entry
/// it is owed. Where a cut has taken that one, a row's reader reads on
/// from the log's first kept index if no change of its own slot past its
/// place is gone, and ends `expired` if one is; a whole's reader misses
/// what was cut, whosever it was. The ring drops two entries in one push,
/// so the reader's own may be the second of them. A start found below the
/// ring is fed the same way when the log is cut before its feed comes, but
/// below a row it needs its slot's records from the start on, the lens's
/// whole value first. Red when any entry gone ends a row's reader, when its
/// place is taken from what the ring dropped past what it is owed, or when
/// below a row it goes on without the whole value.
fn a_row_reader_behind_the_ring_misses_its_own_alone() -> Result<(), String> {
    let (a, b) = (slot("u1"), slot("u2"));
    let (row, root) = ((&["u1"][..], &[][..]), (&[][..], &[][..]));
    // Entry 1 is u1's 1, had. The last entry is large, so its push drops
    // the two before it at once.
    let big = |q, key| rec_at(q, key, &[], &[&[7, 0xe8, 7][..], &[b'x'; 1000]].concat());
    let theirs = [rec(1, "u2", 0), rec(2, "u2", 0), big(3, "u2")];
    let mine = [rec(1, "u2", 0), rec(2, "u1", 0), big(2, "u2")];
    // The lens, the entries from 2, the log's first kept index and its cut,
    // and what is fed of the entries, none when it ends `expired`.
    type Case<'a> = ((&'a [&'a str], &'a [&'a str]), &'a [Vec<u8>; 3], u64, &'a [(u16, u64)], Option<&'a [u64]>);
    let cases: [Case<'_>; 7] = [
        (row, &theirs, 4, &[(b, 2)], Some(&[])),
        (row, &theirs, 4, &[(a, 1), (b, 2)], Some(&[])),
        (row, &mine, 3, &[(a, 1), (b, 1)], Some(&[2])),
        (row, &mine, 4, &[(a, 2), (b, 1)], None),
        (row, &mine, 2, &[(a, 1)], Some(&[2])),
        (root, &theirs, 4, &[(a, 1), (b, 2)], None),
        (root, &theirs, 2, &[(a, 1)], Some(&[1, 2, 3])),
    ];
    for (k, (lens, recs, first, cut, want)) in cases.into_iter().enumerate() {
        let start = batch(&[rec(1, "u1", 0)], T + 1);
        let log: Vec<_> = (2..).zip(recs).map(|(i, r)| (i, batch(core::slice::from_ref(r), T + i))).collect();
        let ring_cap = held(&start) + held(&log[0].1) + held(&log[1].1);
        let mut l = links_with(Dials { ring_cap, ..Dials::default() });
        load(&mut l, &[(a, 0), (b, 0)]);
        apply_at(&mut l, &start, 1);
        let fx = reader(&mut l, 1, lens, Start::Earliest, Until::Never, &[]);
        let (seqs, _, _) = got(&serve(&mut l, &fx, &[], &[], 2)?, 1);
        check(seqs == [1], &format!("case {k}: had {seqs:?}"))?;
        let mut fx = Effects::new();
        for (i, x) in &log {
            fx = apply_at(&mut l, x, *i);
        }
        let kept: Vec<_> = log.iter().filter(|e| e.0 >= first).cloned().collect();
        let (seqs, _, end) = got(&serve(&mut l, &fx, &kept, cut, 2)?, 1);
        let ok = seqs == want.unwrap_or(&[]) && end == want.is_none().then_some(EXPIRED);
        check(ok, &format!("case {k}, the log from {first}, cut {cut:?}: fed {seqs:?} then {end:?}, want {want:?}"))?;
    }
    // Found starts: a row's after a whole's entry 1, and below the row at
    // the whole value in it, cut before each is fed.
    let recs = [rec(1, "u1", 0), rec(1, "u2", 0), rec_at(2, "u1", &["a"], &int(4)), rec(2, "u2", 0)];
    let (below, v2) = ((&["u1"][..], &["a"][..]), Start::Version(Version::new(0, 2).unwrap()));
    for (lens, start, from, want) in
        [(row, Start::Place, At::Entry(entry(1)), Some(&[2][..])), (below, v2, At::Slots(&[][..]), None)]
    {
        let (mut l, log) = logged(1, &["u1", "u2"], &recs);
        reader_from(&mut l, 1, lens, start, Until::Never, from);
        if lens == below {
            picture(&mut l, L1, 1, &[("u1", 2, 0)])?;
        }
        for (first, cut) in [(1, &[][..]), (3, &[(a, 1), (b, 1)])] {
            let (slots, seqs): (Vec<u16>, Vec<u64>) = cut.iter().copied().unzip();
            step(&mut l, Input::LogFrom { link: L1, sub: 1, first, slots: &slots, seqs: &seqs });
            for (index, b) in log.iter().filter(|e| (first..4).contains(&e.0)) {
                step(&mut l, Input::Past { link: L1, sub: 1, batch: b, applied: *index });
            }
        }
        let (seqs, _, end) = got(&drain(&mut l)?, 1);
        let ok = seqs == want.unwrap_or(&[]) && end == want.is_none().then_some(EXPIRED);
        check(ok, &format!("{start:?} cut before its feed: fed {seqs:?} then {end:?}, want {want:?}"))?;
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
/// the time, so it ends `expired` too (V5-105); one past it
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

/// A time past every batch: the reader starts at now (`log-reader.4`;
/// LOG.md pick 6), so its second `SNAP` comes at once, at now's place, and
/// every batch after it, the one stamped before the time too, which its
/// client drops. Red when it waits for a batch stamped after the time.
fn a_time_past_every_batch_starts_at_now() -> Result<(), String> {
    let (mut l, mut log) = model(20, 1 << 20);
    let fx = reader(&mut l, 1, (&["u1"], &[]), Start::Time(T + 25), Until::Never, &[]);
    let (seqs, snaps, end) = got(&serve(&mut l, &fx, &log, &[], 2)?, 1);
    check(
        seqs.is_empty() && snaps == [Some(10); 2] && end.is_none(),
        &format!("at first: {seqs:?}, {snaps:?}, {end:?}"),
    )?;
    let mut fx = Vec::new();
    for (i, q, key, time) in [(21, 11, "u1", 22), (22, 11, "u2", 26), (23, 12, "u1", 27)] {
        let b = batch(&[rec(q, key, 0)], T + time);
        fx.push(apply_at(&mut l, &b, i));
        log.push((i, b));
    }
    let mut msgs = Vec::new();
    for fx in &fx {
        msgs.extend(serve(&mut l, fx, &log, &[], 2)?);
    }
    let (seqs, snaps, end) = got(&msgs, 1);
    check(seqs == [11, 12] && snaps.is_empty() && end.is_none(), &format!("then: {seqs:?}, {snaps:?}, {end:?}"))
}

/// A time's search over a log of Raft's own entries alone, as a group
/// that has taken no write holds: none is past the time, so the reader
/// starts at now (`log-reader.4`). With the batches after it applied
/// while the search waits on the log, and the ring of one byte dropping
/// the first to the log, the search goes on over the log grown since.
/// u1's 1 is stamped `T + 3`, before the time, its 2 at `T + 7`. Red
/// when an empty entry at the search's top reads as past the time, which
/// starts the late one at now too.
fn a_time_over_raft_entries_alone_starts_at_now() -> Result<(), String> {
    for late in [false, true] {
        let mut l = links_with(Dials { ring_cap: 1, ..Dials::default() });
        load(&mut l, &[(slot("u1"), 0), (slot("u2"), 0)]);
        let mut log: Vec<(u64, Vec<u8>)> = (1..=4).map(|i| (i, Vec::new())).collect();
        for (i, b) in &log {
            apply_at(&mut l, b, *i);
        }
        let fx = reader(&mut l, 1, (&["u1"], &[]), Start::Time(T + 5), Until::Never, &[]);
        let mut msgs = if late { Vec::new() } else { serve(&mut l, &fx, &log, &[], 2)? };
        let mut more = Vec::new();
        for (i, q, time) in [(5, 1, 3), (6, 2, 7)] {
            let b = batch(&[rec(q, "u1", 0)], T + time);
            more.push(apply_at(&mut l, &b, i));
            log.push((i, b));
        }
        if late {
            msgs.extend(serve(&mut l, &fx, &log, &[], 2)?);
        }
        for fx in &more {
            msgs.extend(serve(&mut l, fx, &log, &[], 2)?);
        }
        let (seqs, snaps, end) = got(&msgs, 1);
        let (want, from) = if late { (&[2][..], 1) } else { (&[1, 2][..], 0) };
        let ok = seqs == want && snaps == [Some(0), Some(from)] && end.is_none();
        check(ok, &format!("applied late {late}: {seqs:?}, the SNAPs {snaps:?}, {end:?}"))?;
    }
    Ok(())
}

/// A time's search over a log whose top holds Raft's own entries alone,
/// below the ring's first batch: u1's 1 to 3 at `T + 1` to `T + 3`, six
/// empty entries, then u1's 4 at `T + 20` in the ring. A probe among the
/// empty entries meets none past the time up to the search's top, which
/// says nothing of the entries below the probe (`log-reader.4`). Red when
/// it reads as before the time, which starts the reader at the ring's
/// first batch and skips the batches below it stamped after the time.
fn a_time_below_raft_entries_at_the_top_is_found() -> Result<(), String> {
    for (time, want) in [(0, &[1, 2, 3, 4][..]), (1, &[2, 3, 4]), (2, &[3, 4]), (3, &[4]), (19, &[4])] {
        let mut l = links_with(Dials { ring_cap: 1, ..Dials::default() });
        load(&mut l, &[(slot("u1"), 0), (slot("u2"), 0)]);
        let mut log = Vec::new();
        for i in 1..=10u64 {
            let b = match i {
                1..=3 => batch(&[rec(i, "u1", 0)], T + i),
                10 => batch(&[rec(4, "u1", 0)], T + 20),
                _ => Vec::new(),
            };
            apply_at(&mut l, &b, i);
            log.push((i, b));
        }
        let fx = reader(&mut l, 1, (&["u1"], &[]), Start::Time(T + time), Until::Never, &[]);
        let (seqs, snaps, end) = got(&serve(&mut l, &fx, &log, &[], 2)?, 1);
        let ok = seqs == want && snaps == [Some(4), Some(want[0] - 1)] && end.is_none();
        check(ok, &format!("time {time}: {seqs:?}, the SNAPs {snaps:?}, {end:?}, want {want:?}"))?;
    }
    Ok(())
}

/// A start, its cursor, the end, and the sequences fed before `END`.
type EndCase<'a> = (Start, &'a [(u16, u64)], Until<&'a [(u16, Version)]>, &'a [u64]);

/// An end at a place or a version that every end slot has reached, with
/// nothing written past it: once the reader has had every batch up to it,
/// `END` `end` goes at once (LOG.md pick 2, `log-reader.5`), whichever way
/// it came there: live at now, joined from a log feed, after a found start
/// (a count back, a version, a time), from a place below the ring, below
/// a row, and a time that waits at now; in the ring and below it. Red
/// when only a batch past the end ends it: each reader stays open.
fn an_end_no_write_passes_ends_at_once() -> Result<(), String> {
    let a = slot("u1");
    let (now, v10, at10) = (Until::Place(&[][..]), Version::new(0, 10).unwrap(), [(a, Version::new(0, 10).unwrap())]);
    let v7 = Start::Version(Version::new(0, 7).unwrap());
    let cases: [EndCase<'_>; 9] = [
        (Start::Place, &[], now, &[]),
        (Start::Place, &[], Until::Version(v10), &[]),
        (Start::Earliest, &[], now, &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10]),
        (Start::Earliest, &[], Until::Version(v10), &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10]),
        (Start::Back(3), &[], now, &[8, 9, 10]),
        (v7, &[], now, &[7, 8, 9, 10]),
        (Start::Time(T + 12), &[], now, &[7, 8, 9, 10]),
        (Start::Place, &[(a, 4)], Until::Place(&at10), &[5, 6, 7, 8, 9, 10]),
        (Start::Time(T + 25), &[], now, &[]),
    ];
    let u1 = (&["u1"][..], &[][..]);
    for ring in [1 << 20, 1] {
        for (k, (start, cursor, end, want)) in cases.into_iter().enumerate() {
            let (mut l, log) = model(20, ring);
            let fx = reader(&mut l, 1, u1, start, end, cursor);
            let (seqs, _, code) = got(&serve(&mut l, &fx, &log, &[], 2)?, 1);
            let ok = seqs == want && code == Some(wire::code::END) && !l.has(L1, 1);
            check(ok, &format!("case {k} ({start:?} to {end:?}), ring {ring}: {seqs:?} then {code:?}"))?;
        }
        // Below a row: a count back of 1 is fed from the whole value before
        // it, and one from now has nothing to be fed.
        for (start, want) in [(Start::Back(1), &[2, 3, 4, 5, 6, 7, 8, 9][..]), (Start::Place, &[])] {
            let (mut l, log) = field_log(ring);
            let fx = reader(&mut l, 1, (&["u1"], &["a"]), start, now, &[]);
            let (seqs, _, code) = got(&serve_with(&mut l, &fx, &log, &[], 2, &field_rows())?, 1);
            let ok = seqs == want && code == Some(wire::code::END) && !l.has(L1, 1);
            check(ok, &format!("below a row, {start:?}, ring {ring}: {seqs:?} then {code:?}"))?;
        }
    }
    // Fed past its end below the ring, u2's records after it: u1's reader
    // leaves its group once u1's 2 is fed, the root's once u2's 1 is too
    // (each a batch, so the count fed is the count it gets).
    let recs = [rec(1, "u1", 0), rec(2, "u1", 0), rec(1, "u2", 0), rec(2, "u2", 0), rec(3, "u2", 0)];
    let v2 = Version::new(0, 2).unwrap();
    let (at2, third) = (At::Slots(&[(a, v2)][..]), At::Entry(entry(3)));
    for (lens, end, want) in [(u1, at2, &[1, 2][..]), ((&[][..], &[][..]), third, &[1, 2, 1])] {
        let (mut l, log) = logged(1, &["u1", "u2"], &recs);
        reader_from(&mut l, 1, lens, Start::Earliest, Until::Place(end), At::Slots(&[]));
        step(&mut l, Input::LogFrom { link: L1, sub: 1, first: 1, slots: &[], seqs: &[] });
        for (index, b) in &log[..want.len()] {
            step(&mut l, Input::Past { link: L1, sub: 1, batch: b, applied: *index });
        }
        check(l.members(G) == 0, &format!("fed past its end {end:?}, the reader is still a member of its group"))?;
        let (seqs, _, code) = got(&drain(&mut l)?, 1);
        check(seqs == want && code == Some(wire::code::END), &format!("fed past {end:?}: {seqs:?} then {code:?}"))?;
    }
    Ok(())
}

/// A reader from `'earliest'` on a cut log reads all that the log keeps:
/// from its first kept index, each slot from the cut's place (a row's
/// reader, its own slot's), and never ends `expired` for its start (LOG.md
/// pick 6). At the root, at a row and below it, the ring one batch so the
/// feed reads the log; and at the root with the log cut past the ring's
/// first entry. Red when it ends `expired` at once, as its feed named no
/// place and every slot's place lay below the cut; or when it reads the
/// ring's entries that the log has cut.
fn earliest_on_a_cut_log_reads_from_the_cut() -> Result<(), String> {
    let (a, b) = (slot("u1"), slot("u2"));
    // The model's log cut below index 9: u1's and u2's places 4, each
    // kept from its sequence 5.
    let u1s: Vec<u64> = (5..=10).collect();
    let root: Vec<u64> = u1s.iter().flat_map(|&q| [q, q]).collect();
    for (lens, want) in [((&[][..], &[][..]), &root[..]), ((&["u1"][..], &[][..]), &u1s[..])] {
        let (mut l, log) = model(20, 1);
        let fx = reader(&mut l, 1, lens, Start::Earliest, Until::Never, &[]);
        let (seqs, _, end) = got(&serve(&mut l, &fx, &log[8..], &[(a, 4), (b, 4)], 2)?, 1);
        check(seqs == want && end.is_none(), &format!("{lens:?}: {seqs:?} then {end:?}, want {want:?}"))?;
    }
    // Below a row: the field log cut below index 5, u1's place 3.
    let (mut l, log) = field_log(1);
    let fx = reader(&mut l, 1, (&["u1"], &["a"]), Start::Earliest, Until::Never, &[]);
    let (seqs, _, end) = got(&serve_with(&mut l, &fx, &log[4..], &[(a, 3), (b, 1)], 2, &field_rows())?, 1);
    check(seqs == [4, 5, 6, 7, 8, 9] && end.is_none(), &format!("below a row: {seqs:?} then {end:?}"))?;
    // The log cut past the ring's first entry, which holds u1's last change
    // under the cut and an outcome after it: the reader starts at the
    // log's first kept index, not at the ring's first entry.
    let log = [
        batch(&[rec(1, "u1", 1)], T + 1),
        batch(&[rec(2, "u1", 2)], T + 2),
        batch(&[rec(3, "u1", 3), outcome(4, "u1")], T + 3),
        batch(&[rec(5, "u1", 5)], T + 4),
    ];
    let mut l = links_with(Dials { ring_cap: log[2..].iter().map(|x| held(x)).sum(), ..Dials::default() });
    load(&mut l, &[(a, 0), (b, 0)]);
    for (i, x) in (1..).zip(&log) {
        apply_at(&mut l, x, i);
    }
    check(l.ring(G).0 == 2, "the ring holds the last two entries")?;
    reader(&mut l, 1, (&[][..], &[][..]), Start::Earliest, Until::Never, &[]);
    step(&mut l, Input::LogFrom { link: L1, sub: 1, first: 4, slots: &[a], seqs: &[3] });
    let (seqs, _, end) = got(&drain(&mut l)?, 1);
    check(seqs == [5] && end.is_none(), &format!("the ring past the cut: {seqs:?} then {end:?}"))
}

/// A reader from `'earliest'` is told where it starts by a second `SNAP`
/// of no row, as a found start is (LOG.md pick 2): each of its slots at
/// the cut's place where the log was cut, else at the log's start. Sent again from them, as its client sends
/// it after a lost link before its first entry, it reads on from the cut
/// and is not `expired`. Red when only now's `SNAP` comes.
fn earliest_is_told_where_the_cut_left_it() -> Result<(), String> {
    let (a, b) = (slot("u1"), slot("u2"));
    for (cut, want, from) in [(&[(a, 4), (b, 4)][..], Some(4), 8), (&[][..], Some(0), 0)] {
        let (mut l, log) = model(20, 1);
        let fx = reader(&mut l, 1, (&["u1"], &[]), Start::Earliest, Until::Never, &[]);
        let (_, snaps, end) = got(&serve(&mut l, &fx, &log[from..], cut, 2)?, 1);
        let told = snaps.len() == 2 && snaps.get(1) == Some(&want);
        check(told && end.is_none(), &format!("cut {cut:?}: SNAPs at {snaps:?}, then {end:?}"))?;
    }
    let (mut l, log) = model(20, 1);
    let fx = reader(&mut l, 2, (&["u1"], &[]), Start::Place, Until::Never, &[(a, 4)]);
    let (seqs, _, end) = got(&serve(&mut l, &fx, &log[8..], &[(a, 4), (b, 4)], 2)?, 2);
    check(seqs == [5, 6, 7, 8, 9, 10] && end.is_none(), &format!("sent again: {seqs:?} then {end:?}"))
}
