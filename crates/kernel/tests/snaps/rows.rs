//! The rows of a group's local snapshot, each named for what it holds. The
//! ids that turn a row red when switched off are named in
//! `tests/snap.rs`.

use kernel::index::Key;
use kernel::snap::{installed, keeps, Cut, Keep, Load, Log as Span, Piece, Size, Trim, PIECE};
use kernel::{Chunks, Input, Share, TableItem, BAD_SHAPE};
use wire::answer::LAPSED;
use wire::snapshot::{read, Answer as Kept, HAS_CURRENT, HAS_VERSION};
use wire::value::Value;
use wire::Version;

use super::*;

/// Every row, by name.
pub const ROWS: Table = &[
    ("a_cut_reads_back_and_holds_every_row_there", a_cut_reads_back_and_holds_every_row_there),
    ("a_cut_is_in_slot_then_key_order", a_cut_is_in_slot_then_key_order),
    ("a_removed_row_is_cut_as_an_absent_row", a_removed_row_is_cut_as_an_absent_row),
    ("long_rows_are_cut_whole", long_rows_are_cut_whole),
    ("a_new_group_cuts_no_row_and_every_slot_at_0", a_new_group_cuts_no_row_and_every_slot_at_0),
    ("a_cut_stands_at_the_applied_index", a_cut_stands_at_the_applied_index),
    ("the_cursor_is_each_held_slots_sequence", the_cursor_is_each_held_slots_sequence),
    ("the_cut_holds_each_streams_mark_and_kept_answers", the_cut_holds_each_streams_mark_and_kept_answers),
    ("the_cut_holds_the_ended_sessions", the_cut_holds_the_ended_sessions),
    ("the_cut_holds_the_writer_time", the_cut_holds_the_writer_time),
    ("the_cut_holds_a_sessions_groups_lapses_and_lease_times", the_cut_holds_a_sessions_groups_lapses_and_lease_times),
    ("a_cut_refuses_lapses_or_leases_out_of_order", a_cut_refuses_lapses_or_leases_out_of_order),
    ("a_leader_and_a_follower_cut_the_same_bytes", a_leader_and_a_follower_cut_the_same_bytes),
    (
        "copies_with_another_index_key_or_chunks_cut_the_same_bytes",
        copies_with_another_index_key_or_chunks_cut_the_same_bytes,
    ),
    ("a_copy_that_takes_and_listens_cuts_the_same_bytes", a_copy_that_takes_and_listens_cuts_the_same_bytes),
    ("a_copy_loaded_mid_log_cuts_the_same_bytes", a_copy_loaded_mid_log_cuts_the_same_bytes),
    ("a_cut_in_pieces_of_any_size_gives_the_same_bytes", a_cut_in_pieces_of_any_size_gives_the_same_bytes),
    ("a_cut_sees_no_edit_made_after_its_index", a_cut_sees_no_edit_made_after_its_index),
    ("a_cut_on_a_leader_sees_none_of_its_later_writes", a_cut_on_a_leader_sees_none_of_its_later_writes),
    ("a_place_made_after_the_cut_is_not_in_it", a_place_made_after_the_cut_is_not_in_it),
    ("a_piece_holds_at_most_its_rows", a_piece_holds_at_most_its_rows),
    ("a_piece_of_no_bytes_still_takes_a_row", a_piece_of_no_bytes_still_takes_a_row),
    ("a_walk_ends_at_its_key_bytes", a_walk_ends_at_its_key_bytes),
    ("a_cut_that_missed_an_entry_panics", a_cut_that_missed_an_entry_panics),
    ("a_piece_ends_at_the_row_that_reaches_its_bytes", a_piece_ends_at_the_row_that_reaches_its_bytes),
    ("a_cut_takes_about_a_step_a_walk_and_a_step_a_piece", a_cut_takes_about_a_step_a_walk_and_a_step_a_piece),
    ("a_load_then_a_cut_gives_the_same_bytes", a_load_then_a_cut_gives_the_same_bytes),
    ("a_loaded_copy_holds_the_same_rows_and_tables", a_loaded_copy_holds_the_same_rows_and_tables),
    ("a_loaded_copy_applies_the_rest_of_the_log", a_loaded_copy_applies_the_rest_of_the_log),
    ("a_loaded_copy_answers_a_repeat_as_the_first_copy_did", a_loaded_copy_answers_a_repeat_as_the_first_copy_did),
    ("a_loaded_copy_refuses_an_attempt_of_an_ended_session", a_loaded_copy_refuses_an_attempt_of_an_ended_session),
    ("a_loaded_copy_reads_its_rows_after_a_take", a_loaded_copy_reads_its_rows_after_a_take),
    ("a_calls_kept_answer_crosses_a_load", a_calls_kept_answer_crosses_a_load),
    ("a_loaded_leader_refuses_a_field_write_below_bytes", a_loaded_leader_refuses_a_field_write_below_bytes),
    (
        "a_remove_of_a_removed_row_after_a_load_answers_and_cuts_as_before",
        a_remove_of_a_removed_row_after_a_load_answers_and_cuts_as_before,
    ),
    ("a_load_in_pieces_of_any_size_is_the_same", a_load_in_pieces_of_any_size_is_the_same),
    ("a_load_into_a_group_with_rows_is_refused", a_load_into_a_group_with_rows_is_refused),
    ("a_load_of_another_groups_snapshot_is_refused", a_load_of_another_groups_snapshot_is_refused),
    ("an_install_keeps_the_log_after_its_index_and_term", an_install_keeps_the_log_after_its_index_and_term),
    ("an_install_drops_the_whole_log_when_the_term_differs", an_install_drops_the_whole_log_when_the_term_differs),
    (
        "an_install_drops_the_whole_log_when_no_entry_is_at_its_index",
        an_install_drops_the_whole_log_when_no_entry_is_at_its_index,
    ),
    ("no_log_goes_before_a_snapshot_is_flushed", no_log_goes_before_a_snapshot_is_flushed),
    ("log_goes_only_below_the_flushed_snapshots_index", log_goes_only_below_the_flushed_snapshots_index),
    ("an_older_flush_never_moves_the_floor_back", an_older_flush_never_moves_the_floor_back),
    ("the_history_window_holds_the_log_back", the_history_window_holds_the_log_back),
    ("a_reader_or_a_pin_holds_the_log_back", a_reader_or_a_pin_holds_the_log_back),
    ("the_newest_segment_never_goes", the_newest_segment_never_goes),
    ("a_segment_goes_once_its_last_entry_is_below_the_floor", a_segment_goes_once_its_last_entry_is_below_the_floor),
    ("a_segment_a_reader_needs_stays", a_segment_a_reader_needs_stays),
    ("the_newest_snapshot_and_one_being_written_stay", the_newest_snapshot_and_one_being_written_stay),
    ("the_history_windows_snapshot_stays", the_history_windows_snapshot_stays),
    ("a_snapshot_a_pin_names_stays", a_snapshot_a_pin_names_stays),
    ("an_older_snapshot_goes", an_older_snapshot_goes),
];

/// A leader's history and a follower that applied all of it.
fn both(seed: u64, batches: u32) -> (Copy, Copy) {
    let l = history(seed, batches);
    let f = follower(&OPTS, &l.log, l.last());
    (l, f)
}

/// The rows of a snapshot file, owned, absent rows among them with no
/// bytes.
fn rows_of(bytes: &[u8]) -> Result<Vec<Owned>, String> {
    let s = read(bytes).map_err(|e| format!("the snapshot does not read: {e:?}"))?;
    Ok(s.rows().map(|r| (r.key.to_vec(), r.version, r.bytes.to_vec())).collect())
}

fn a_cut_reads_back_and_holds_every_row_there() -> Result<(), String> {
    let (_, f) = both(1, 60);
    let file = snapshot(&f, PIECE);
    let (there, absent): (Vec<Owned>, Vec<Owned>) = rows_of(&file)?.into_iter().partition(|r| !r.2.is_empty());
    hold(there.len() > 40, &format!("the history leaves {} rows; the row wants more than 40", there.len()))?;
    // The keys a remove took out are absent rows, none of them a row there.
    hold(!absent.is_empty(), "the history removes rows")?;
    let keys: Vec<Vec<u8>> = there.iter().map(|r| r.0.clone()).collect();
    hold(absent.iter().all(|a| !keys.contains(&a.0)), "an absent row's key is a row there")?;
    same("the cut's rows there and the rows there", there, f.rows())
}

fn a_cut_is_in_slot_then_key_order() -> Result<(), String> {
    let (_, f) = both(2, 80);
    let rows = rows_of(&snapshot(&f, PIECE))?;
    let long = rows.iter().filter(|r| r.0.len() > 30).count();
    hold(long > 3, "the history makes rows whose keys share a long prefix")?;
    for pair in rows.windows(2) {
        let (a, b) = (&pair[0].0, &pair[1].0);
        if (slot(a), a) >= (slot(b), b) {
            return Err(format!("rows out of order: {a:?} then {b:?}"));
        }
    }
    Ok(())
}

fn a_removed_row_is_cut_as_an_absent_row() -> Result<(), String> {
    let mut l = Copy::leader(&OPTS);
    let set = |row: &str, number, v: i32| W {
        part: "a".into(),
        row: row.into(),
        op: Op::Set(Value::Int(v)),
        stream: 11,
        number,
        before: number - 1,
        copy: 0,
    };
    let remove = |row: &str, number| W { op: Op::Remove, ..set(row, number, 0) };
    l.write(&[set("x", 1, 1), set("y", 2, 2), set("z", 3, 3)], 10, None);
    l.write(&[remove("x", 4), remove("y", 5)], 11, None);
    l.write(&[set("y", 6, 9)], 12, None);
    let rows = rows_of(&snapshot(&l, PIECE))?;
    let keys: Vec<Vec<u8>> = rows.iter().map(|r| r.0.clone()).collect();
    hold(keys.contains(&key("a", "z")), "a row there is not in the cut")?;
    // The removed row keeps its key and its remove's version, with no
    // value (SHAPES 9 field 7).
    let x = rows.iter().find(|r| r.0 == key("a", "x")).ok_or("a removed row is not in the cut")?;
    same("the removed row", (x.1, x.2.is_empty()), (Version::new(0, 4).unwrap_or(Version::ZERO), true))?;
    let y = rows.iter().find(|r| r.0 == key("a", "y")).ok_or("a row set again is not in the cut")?;
    same("the row set again's value", y.2.clone(), bytes(&Value::Int(9)))
}

fn long_rows_are_cut_whole() -> Result<(), String> {
    let mut l = Copy::leader(&OPTS);
    let big = Value::Bytes((0..70_000u32).map(|i| u8::try_from(i % 251).unwrap_or(0)).collect());
    let long = Value::Text("x".repeat(3_000));
    let w = |row: &str, number, v: Value| W {
        part: "b".into(),
        row: row.into(),
        op: Op::Set(v),
        stream: 11,
        number,
        before: number - 1,
        copy: 0,
    };
    l.write(&[w("big", 1, big.clone()), w("long", 2, long.clone()), w("small", 3, Value::Int(1))], 10, None);
    l.write(&[w("big2", 4, big.clone())], 11, None);
    let rows = rows_of(&snapshot(&l, Size { rows: 2, bytes: 100, places: 2, keys: u32::MAX }))?;
    same("rows", rows.len(), 4)?;
    same("the long rows", rows, l.rows())
}

fn a_new_group_cuts_no_row_and_every_slot_at_0() -> Result<(), String> {
    let x = Copy::new(&OPTS);
    let file = snapshot(&x, PIECE);
    let s = read(&file).map_err(|e| format!("the snapshot does not read: {e:?}"))?;
    same("rows", s.rows().count(), 0)?;
    same("index", s.index, 0)?;
    let cursor: Vec<(u16, Version)> = s.cursor.collect();
    same("the cursor's slots", cursor.len(), 4096)?;
    hold(cursor.iter().all(|&(_, v)| v == Version::ZERO), "a slot of a new group at a sequence past 0")
}

fn a_cut_stands_at_the_applied_index() -> Result<(), String> {
    let (l, f) = both(3, 20);
    let mut x = follower(&OPTS, &l.log, 7);
    let c = cut_whole(&x, PIECE);
    same("a follower at 7's cut", c.cut.index(), 7)?;
    x.follow(&l.log, 8, l.last());
    same("a follower at the end's cut", cut_whole(&x, PIECE).cut.index(), f.g.applied())?;
    let file = snapshot(&f, PIECE);
    let s = read(&file).map_err(|e| format!("{e:?}"))?;
    same("the file's index and term", (s.index, s.term), (l.last(), 1))
}

fn the_cursor_is_each_held_slots_sequence() -> Result<(), String> {
    let (_, f) = both(4, 40);
    let file = snapshot(&f, PIECE);
    let s = read(&file).map_err(|e| format!("{e:?}"))?;
    let cursor: Vec<(u16, Version)> = s.cursor.collect();
    let seqs: Vec<(u16, Version)> = f
        .table()
        .iter()
        .filter_map(|t| match *t {
            TableItem::Seq { slot, seq } => Some((u16::try_from(slot).ok()?, Version::new(0, seq).ok()?)),
            _ => None,
        })
        .collect();
    hold(seqs.iter().any(|s| s.1 != Version::ZERO), "the history moves a sequence")?;
    same("the cursor and the slots' sequences", cursor, seqs)
}

/// One kept answer as a test reads it: its number, index, code, version
/// and current version.
type Answered = (u64, u64, u8, Option<Version>, Option<Version>);

/// One stream as a test reads it: its slot, stream, mark and answers.
type Noted = (u16, u64, u64, Vec<Answered>);

/// A group's streams as its table shows them, each with its mark and its
/// kept answers, by slot then stream; only streams with a kept answer.
fn streams_of(x: &Copy) -> Vec<Noted> {
    let mut out: Vec<Noted> = Vec::new();
    let table = x.table();
    for t in &table {
        if let TableItem::Kept { slot, stream, number, code, version, current, index } = *t {
            let slot = u16::try_from(slot).unwrap_or(u16::MAX);
            let mark = table
                .iter()
                .find_map(|m| match *m {
                    TableItem::Mark { slot: s, stream: st, mark } if u32::from(slot) == s && st == stream => Some(mark),
                    _ => None,
                })
                .unwrap_or(0);
            match out.iter_mut().find(|e| e.0 == slot && e.1 == stream) {
                Some(e) => e.3.push((number, index, code, version, current)),
                None => out.push((slot, stream, mark, vec![(number, index, code, version, current)])),
            }
        }
    }
    out.sort_by_key(|e| (e.0, e.1));
    for e in &mut out {
        e.3.sort_by_key(|k| k.0);
    }
    out
}

fn the_cut_holds_each_streams_mark_and_kept_answers() -> Result<(), String> {
    let (_, f) = both(5, 60);
    let file = snapshot(&f, PIECE);
    let s = read(&file).map_err(|e| format!("{e:?}"))?;
    let got: Vec<_> = s
        .streams()
        .iter()
        .map(|st| {
            let answers: Vec<_> = st
                .answers
                .iter()
                .map(|a: &Kept| {
                    let version = a.position.filter(|p| p.0 == HAS_VERSION).map(|p| p.1);
                    let current = a.position.filter(|p| p.0 == HAS_CURRENT).map(|p| p.1);
                    (a.number, a.index, a.code, version, current)
                })
                .collect();
            (st.slot, st.stream, st.high, answers)
        })
        .collect();
    let want = streams_of(&f);
    hold(want.len() >= 3, &format!("the history notes {} streams; the row wants 3 or more", want.len()))?;
    same("the cut's streams and the group's", got, want)?;
    for st in s.streams() {
        let low = st.answers.first().map_or(0, |a| a.number);
        same("a stream's floor, its lowest kept number", st.floor, low)?;
    }
    Ok(())
}

fn the_cut_holds_the_ended_sessions() -> Result<(), String> {
    let (_, f) = both(6, 30);
    let file = snapshot(&f, PIECE);
    let s = read(&file).map_err(|e| format!("{e:?}"))?;
    same("the ended sessions", s.sessions(), vec![S])
}

fn the_cut_holds_the_writer_time() -> Result<(), String> {
    let (_, f) = both(7, 30);
    let file = snapshot(&f, PIECE);
    let s = read(&file).map_err(|e| format!("{e:?}"))?;
    let time = f.table().iter().find_map(|t| if let TableItem::Time(t) = *t { Some(t) } else { None });
    hold(time.is_some_and(|t| t > 1_000), "the history moves writer time")?;
    same("the writer time", Some(s.writer_time), time)
}

/// Since G2's review: a group of `#sessions` carries what Node keeps of
/// it from its log, the sessions it lapsed and each lease's writer time,
/// which Node hands the cut at its open (SHAPES 9 field 8, tables 6 and 7).
fn the_cut_holds_a_sessions_groups_lapses_and_lease_times() -> Result<(), String> {
    let (_, f) = both(32, 20);
    let mut cut = Cut::open(&f.g);
    cut.sessions([3, 8], [(5, 1_766_400_000_100), (11, 1_766_399_999_000)]);
    let mut piece = Piece::new();
    let mut rows = Vec::new();
    loop {
        piece.clear();
        let done = cut.piece(&f.g, &f.c, PIECE, &mut piece);
        rows.extend(piece.rows().map(|r| (r.key.to_vec(), r.version, r.bytes.to_vec())));
        if done {
            break;
        }
    }
    let bytes = file(&OPTS, &cut, 1, &rows);
    let s = read(&bytes).map_err(|e| format!("{e:?}"))?;
    same("the sessions lapsed", s.lapsed(), vec![3, 8])?;
    same("the leases' writer times", s.leases(), vec![(5, 1_766_400_000_100), (11, 1_766_399_999_000)])?;
    // Any other group's are empty.
    let other = read(&snapshot(&f, PIECE)).map_err(|e| format!("{e:?}"))?.lapsed();
    same("a group that was handed none", other, Vec::new())
}

fn a_cut_refuses_lapses_or_leases_out_of_order() -> Result<(), String> {
    let (_, f) = both(33, 10);
    panics("lapses out of order", || Cut::open(&f.g).sessions([8, 3], []))?;
    panics("a lapse twice", || Cut::open(&f.g).sessions([3, 3], []))?;
    panics("a lease twice", || Cut::open(&f.g).sessions([], [(5, 2), (5, 1)]))
}

fn a_leader_and_a_follower_cut_the_same_bytes() -> Result<(), String> {
    let (l, f) = both(8, 80);
    same_bytes("the leader's and the follower's snapshots", &snapshot(&l, PIECE), &snapshot(&f, PIECE))
}

fn copies_with_another_index_key_or_chunks_cut_the_same_bytes() -> Result<(), String> {
    let (l, f) = both(9, 80);
    let keyed = GroupOpts { key: Key::new([0xa5; 16]), ..OPTS };
    let k = follower(&keyed, &l.log, l.last());
    // Chunks another group took places from first.
    let mut shared = Copy::new(&OPTS);
    shared.c = Chunks::new();
    let mut other = Share::new();
    for _ in 0..1_500 {
        other.give(&mut shared.c);
    }
    shared.follow(&l.log, 1, l.last());
    let want = snapshot(&f, PIECE);
    same_bytes("another index key", &snapshot(&k, PIECE), &want)?;
    same_bytes("chunks shared with another group", &snapshot(&shared, PIECE), &want)
}

fn a_copy_that_takes_and_listens_cuts_the_same_bytes() -> Result<(), String> {
    let (l, f) = both(10, 60);
    let mut x = Copy::new(&OPTS);
    x.step(Input::Listen(true));
    for e in l.log.clone() {
        x.apply_entry(&e, None);
        if e.0 % 3 == 0 {
            x.step(Input::Take);
        }
    }
    same_bytes("a copy that takes and listens", &snapshot(&x, PIECE), &snapshot(&f, PIECE))
}

fn a_copy_loaded_mid_log_cuts_the_same_bytes() -> Result<(), String> {
    let (l, f) = both(11, 80);
    let mid = l.last() / 2;
    let m = follower(&OPTS, &l.log, mid);
    let mut x = loaded(&OPTS, &snapshot(&m, PIECE), PIECE)?;
    x.follow(&l.log, mid + 1, l.last());
    same_bytes("a copy loaded at the middle and the full follower", &snapshot(&x, PIECE), &snapshot(&f, PIECE))
}

fn a_cut_in_pieces_of_any_size_gives_the_same_bytes() -> Result<(), String> {
    let (_, f) = both(12, 80);
    let want = snapshot(&f, PIECE);
    for size in [
        Size { rows: 1, bytes: 1, places: 1, keys: 1 },
        Size { rows: 1, bytes: u32::MAX, places: 1, keys: u32::MAX },
        Size { rows: 7, bytes: 1 << 20, places: 7, keys: u32::MAX },
        Size { rows: 64, bytes: 300, places: 64, keys: u32::MAX },
        Size { rows: 16, bytes: 1 << 20, places: u32::MAX, keys: 40 },
        Size { rows: u32::MAX, bytes: u32::MAX, places: u32::MAX, keys: u32::MAX },
    ] {
        same_bytes(&format!("pieces of {size:?}"), &snapshot(&f, size), &want)?;
    }
    Ok(())
}

/// Opens a cut of `x` and, while it is open, applies `log` from `from` on,
/// one entry before each piece of `size`, the cut given each entry first:
/// the cut's rows.
fn cut_while_applying(x: &mut Copy, log: &Log, from: u64, size: Size) -> Result<(Cut, Vec<Owned>), String> {
    let mut cut = Cut::open(&x.g);
    let mut later = log.iter().filter(|e| e.0 >= from).cloned();
    let mut piece = Piece::new();
    let mut rows = Vec::new();
    let mut steps = 0u32;
    loop {
        if let Some(e) = later.next() {
            x.apply_entry(&e, Some(&mut cut));
        }
        piece.clear();
        let done = cut.piece(&x.g, &x.c, size, &mut piece);
        rows.extend(piece.rows().map(|r| (r.key.to_vec(), r.version, r.bytes.to_vec())));
        steps += 1;
        if steps > 1_000_000 {
            return Err("a cut that never ends".into());
        }
        if done {
            break;
        }
    }
    for e in later {
        x.apply_entry(&e, None);
    }
    Ok((cut, rows))
}

fn a_cut_sees_no_edit_made_after_its_index() -> Result<(), String> {
    let (l, _) = both(13, 120);
    let mid = l.last() / 2;
    let want = snapshot(&follower(&OPTS, &l.log, mid), PIECE);
    for size in
        [Size { rows: 1, bytes: 1, places: 1, keys: 1 }, Size { rows: 3, bytes: 1 << 20, places: 3, keys: u32::MAX }]
    {
        let mut x = follower(&OPTS, &l.log, mid);
        let (cut, rows) = cut_while_applying(&mut x, &l.log, mid + 1, size)?;
        hold(x.g.applied() > mid + 20, "entries applied while the cut is open")?;
        same_bytes(&format!("a cut in pieces of {size:?} while entries apply"), &file(&OPTS, &cut, 1, &rows), &want)?;
    }
    Ok(())
}

fn a_cut_on_a_leader_sees_none_of_its_later_writes() -> Result<(), String> {
    let mut l = Copy::leader(&OPTS);
    let mut script = Script::new(14);
    script.run(&mut l, 50, 30, None);
    let want = snapshot(&l, PIECE);
    let mut cut = Cut::open(&l.g);
    let mut piece = Piece::new();
    let mut rows = Vec::new();
    loop {
        let ws = script.batch(30);
        script_write(&mut l, &ws, &mut cut);
        piece.clear();
        let done = cut.piece(&l.g, &l.c, Size { rows: 2, bytes: 1 << 20, places: 2, keys: u32::MAX }, &mut piece);
        rows.extend(piece.rows().map(|r| (r.key.to_vec(), r.version, r.bytes.to_vec())));
        if done {
            break;
        }
    }
    same_bytes("a leader's cut while it writes on", &file(&OPTS, &cut, 1, &rows), &want)
}

fn script_write(l: &mut Copy, ws: &[W], cut: &mut Cut) {
    let clock = 5_000 + l.last();
    l.write(ws, clock, Some(cut));
}

/// A piece whose bytes are 0 still takes a row a step, as one of 1 byte
/// does, so a cut and a load in such pieces end. Found at G2's review:
/// neither ever did.
fn a_piece_of_no_bytes_still_takes_a_row() -> Result<(), String> {
    let (_, f) = both(34, 30);
    let size = Size { rows: 4, bytes: 0, places: 4, keys: u32::MAX };
    let want = snapshot(&f, Size { bytes: 1, ..size });
    let mut cut = Cut::open(&f.g);
    let mut piece = Piece::new();
    let mut rows = Vec::new();
    for _ in 0..100_000 {
        piece.clear();
        let done = cut.piece(&f.g, &f.c, size, &mut piece);
        rows.extend(piece.rows().map(|r| (r.key.to_vec(), r.version, r.bytes.to_vec())));
        if done {
            same_bytes("a cut in pieces of no bytes", &file(&OPTS, &cut, 1, &rows), &want)?;
            let x = loaded(&OPTS, &want, size)?;
            return same("a load in pieces of no bytes", x.rows(), f.rows());
        }
    }
    Err("a cut in pieces of no bytes never ends".into())
}

/// A walk ends at its key bytes as well as at its places, since a key may
/// be 16 MiB: with a cap of one byte, each walk takes one place, and the
/// cut is the same. Since G2's review: a walk was bounded by places alone.
fn a_walk_ends_at_its_key_bytes() -> Result<(), String> {
    let (_, f) = both(36, 40);
    let places = f.g.key_index().len();
    let want = snapshot(&f, PIECE);
    let size = Size { keys: 1, ..PIECE };
    let mut cut = Cut::open(&f.g);
    let mut piece = Piece::new();
    let mut rows = Vec::new();
    // The first pass's steps: the streams' and the walks'.
    let mut first = 0u32;
    loop {
        piece.clear();
        first += u32::from(!cut.handing_out());
        let done = cut.piece(&f.g, &f.c, size, &mut piece);
        rows.extend(piece.rows().map(|r| (r.key.to_vec(), r.version, r.bytes.to_vec())));
        if done {
            break;
        }
    }
    hold(first >= places, &format!("{first} steps of the first pass for {places} places, one a walk"))?;
    same_bytes("a cut with walks of one key", &file(&OPTS, &cut, 1, &rows), &want)
}

/// Node hands the cut every entry before the group applies it. A piece
/// after an entry the cut was not handed panics, and so does a keep of
/// the entry after one it missed: the cut would be wrong with no sign.
/// Found at G2's review: neither did.
fn a_cut_that_missed_an_entry_panics() -> Result<(), String> {
    let (l, _) = both(35, 40);
    let mid = l.last() / 2;
    let e = |i: u64| l.log.iter().find(|e| e.0 == i).cloned().expect("the entry");
    let mut x = follower(&OPTS, &l.log, mid);
    let mut cut = Cut::open(&x.g);
    x.apply_entry(&e(mid + 1), None);
    panics("a piece after an entry the cut missed", || {
        cut.piece(&x.g, &x.c, PIECE, &mut Piece::new());
    })?;
    let mut x = follower(&OPTS, &l.log, mid);
    let mut cut = Cut::open(&x.g);
    x.apply_entry(&e(mid + 1), None);
    panics("a keep after an entry the cut missed", || x.apply_entry(&e(mid + 2), Some(&mut cut)))?;
    // Handed each entry, it reads on.
    let mut x = follower(&OPTS, &l.log, mid);
    let (cut, rows) = cut_while_applying(&mut x, &l.log, mid + 1, PIECE)?;
    hold(cut.index() == mid && !rows.is_empty(), "a cut handed each entry")
}

fn a_place_made_after_the_cut_is_not_in_it() -> Result<(), String> {
    let mut l = Copy::leader(&OPTS);
    let w = |row: &str, number| W {
        part: "c".into(),
        row: row.into(),
        op: Op::Set(Value::Int(1)),
        stream: 11,
        number,
        before: number - 1,
        copy: 0,
    };
    l.write(&[w("old", 1)], 10, None);
    let mut cut = Cut::open(&l.g);
    l.write(&[w("new", 2), w("newer", 3)], 11, Some(&mut cut));
    let mut piece = Piece::new();
    while !cut.piece(&l.g, &l.c, PIECE, &mut piece) {}
    let keys: Vec<Vec<u8>> = piece.rows().map(|r| r.key.to_vec()).collect();
    same("the cut's rows", keys, vec![key("c", "old")])
}

fn a_piece_holds_at_most_its_rows() -> Result<(), String> {
    let (_, f) = both(15, 80);
    for rows in [1, 2, 5, 16] {
        let c = cut_whole(&f, Size { rows, bytes: u32::MAX, places: rows, keys: u32::MAX });
        hold(c.pieces.iter().all(|p| p.0 <= rows), &format!("a piece past {rows} rows: {:?}", c.pieces))?;
        hold(
            c.pieces.iter().rev().skip(1).all(|p| p.0 == rows),
            &format!("a piece short of {rows} rows but the last"),
        )?;
    }
    Ok(())
}

fn a_piece_ends_at_the_row_that_reaches_its_bytes() -> Result<(), String> {
    let (_, f) = both(16, 80);
    let bytes = 600;
    let c = cut_whole(&f, Size { rows: u32::MAX, bytes, places: u32::MAX, keys: u32::MAX });
    let mut at = 0;
    let n = c.pieces.len();
    for (i, &(count, size)) in c.pieces.iter().enumerate() {
        let rows = &c.rows[at..at + usize::try_from(count).unwrap_or(0)];
        at += rows.len();
        let sum = |rs: &[Owned]| rs.iter().map(|r| (r.0.len() + r.2.len()) as u64).sum::<u64>();
        same("a piece's bytes, its keys' and values'", size, sum(rows))?;
        if i + 1 < n {
            hold(size >= u64::from(bytes), &format!("piece {i} ends short of its bytes: {size}"))?;
        }
        hold(
            sum(&rows[..rows.len() - 1]) < u64::from(bytes),
            &format!("piece {i} goes on past the row that reaches its bytes"),
        )?;
    }
    same("the rows in the pieces", at, c.rows.len())
}

fn a_cut_takes_about_a_step_a_walk_and_a_step_a_piece() -> Result<(), String> {
    let (_, f) = both(17, 120);
    // Every place is a row of the cut, there or absent.
    let places = f.g.key_index().len();
    let rows = u32::try_from(cut_whole(&f, PIECE).rows.len()).unwrap_or(u32::MAX);
    same("the cut's rows, one a place", rows, places)?;
    let size = Size { rows: 8, bytes: u32::MAX, places: 16, keys: u32::MAX };
    let c = cut_whole(&f, size);
    let most = places.div_ceil(16) + rows.div_ceil(8) + 2;
    hold(c.steps <= most, &format!("{} steps for {places} places and {rows} rows; at most {most}", c.steps))
}

fn a_load_then_a_cut_gives_the_same_bytes() -> Result<(), String> {
    let (_, f) = both(18, 80);
    let want = snapshot(&f, PIECE);
    let x = loaded(&OPTS, &want, PIECE)?;
    same_bytes("a load then a cut", &snapshot(&x, PIECE), &want)
}

fn a_loaded_copy_holds_the_same_rows_and_tables() -> Result<(), String> {
    let (_, f) = both(19, 80);
    let x = loaded(&OPTS, &snapshot(&f, PIECE), PIECE)?;
    same("the applied index", x.g.applied(), f.g.applied())?;
    same("the rows", x.rows(), f.rows())?;
    same("the tables", x.table(), f.table())
}

fn a_loaded_copy_applies_the_rest_of_the_log() -> Result<(), String> {
    let (l, f) = both(20, 80);
    let mid = l.last() / 3;
    let mut x = loaded(&OPTS, &snapshot(&follower(&OPTS, &l.log, mid), PIECE), PIECE)?;
    x.follow(&l.log, mid + 1, l.last());
    same("the applied index", x.g.applied(), f.g.applied())?;
    same("the rows", x.rows(), f.rows())?;
    same("the tables", x.table(), f.table())
}

fn a_loaded_copy_answers_a_repeat_as_the_first_copy_did() -> Result<(), String> {
    let mut l = Copy::leader(&OPTS);
    let w =
        W { part: "d".into(), row: "r".into(), op: Op::Set(Value::Int(3)), stream: 12, number: 1, before: 0, copy: 0 };
    l.write(core::slice::from_ref(&w), 10, None);
    let first = l.write(&[W { number: 2, ..w.clone() }], 11, None);
    hold(first.is_some(), "the second write is logged")?;
    let mut x = loaded(&OPTS, &snapshot(&l, PIECE), PIECE)?;
    x.gain(2);
    let answers = x.judge(&[W { number: 2, copy: 1, ..w }]);
    let said: Vec<(u64, u8, bool)> = answers.iter().map(|a| (a.reply.ask, a.code, a.version.is_some())).collect();
    same("a copy of a logged write, on the loaded copy", said, vec![(2, 0, true)])?;
    let v = answers[0].version;
    let row = x.read(&key("d", "r"));
    same("the repeat's version, the row's", v, x.rows().first().map(|r| r.1))?;
    hold(row.is_none() || row.is_some_and(|r| Some(r.0) == v), "the row read")
}

fn a_loaded_copy_refuses_an_attempt_of_an_ended_session() -> Result<(), String> {
    let (_, f) = both(21, 30);
    let mut x = loaded(&OPTS, &snapshot(&f, PIECE), PIECE)?;
    x.gain(2);
    let attempt =
        W { part: "e".into(), row: "r".into(), op: Op::Set(Value::Int(1)), stream: S, number: 5, before: 4, copy: 0 };
    let answers = x.judge(&[attempt]);
    let said: Vec<(u64, u8)> = answers.iter().map(|a| (a.reply.ask, a.code)).collect();
    same("an attempt of the ended session, on the loaded copy", said, vec![(5, LAPSED)])
}

fn a_loaded_copy_reads_its_rows_after_a_take() -> Result<(), String> {
    let (_, f) = both(22, 60);
    let mut x = loaded(&OPTS, &snapshot(&f, PIECE), PIECE)?;
    x.step(Input::Take);
    let rows = f.rows();
    for (k, v, b) in &rows {
        same("a row read after the take", x.read(k), Some((*v, b.clone())))?;
    }
    same("the rows counted", x.g.count(), u64::try_from(rows.len()).unwrap_or(0))
}

/// A call's kept answer crosses a load whole: a copy of a logged call is
/// answered by a loaded copy as by the copy that applied the log,
/// `skipped`, since a call's answer is its run's. Since G2's review: the
/// cut could drop a kept answer's `skipped` with no row red.
fn a_calls_kept_answer_crosses_a_load() -> Result<(), String> {
    let mut l = Copy::leader(&OPTS);
    let at_once = l.call("c", "x", 14, 1, 0);
    hold(at_once.is_empty(), "a call is answered by its run, not at once")?;
    l.log_batch(10, None).ok_or("the call is logged")?;
    let mut x = loaded(&OPTS, &snapshot(&l, PIECE), PIECE)?;
    let mut f = follower(&OPTS, &l.log, l.last());
    let mut said = Vec::new();
    for c in [&mut x, &mut f] {
        c.gain(2);
        let index = c.last();
        c.step(Input::Committed { index });
        let answers = c.call("c", "x", 14, 1, 1);
        said.push(answers.iter().map(|a| (a.reply.ask, a.code, a.skipped)).collect::<Vec<_>>());
    }
    same("the full copy's answer to a copy of the call", said[1].clone(), vec![(1, 0, true)])?;
    same("the loaded copy's answer and the full copy's", said[0].clone(), said[1].clone())
}

/// A loaded copy knows which rows hold bytes, as the copy that applied
/// their writes does: a field write below a bytes field is refused
/// `bad-shape` by both when they lead (`shape-rule.3`). Since G2's
/// review: the load could take every row as holding no bytes with no row
/// red.
fn a_loaded_leader_refuses_a_field_write_below_bytes() -> Result<(), String> {
    let mut l = Copy::leader(&OPTS);
    let w = |op, number| W { part: "b".into(), row: "x".into(), op, stream: 13, number, before: number - 1, copy: 0 };
    let v = Value::Object(vec![("f".into(), Value::Int(7)), ("b".into(), Value::Bytes(vec![1, 2, 3]))]);
    l.write(&[w(Op::Set(v), 1)], 10, None).ok_or("the set is logged")?;
    let mut x = loaded(&OPTS, &snapshot(&l, PIECE), PIECE)?;
    let mut f = follower(&OPTS, &l.log, l.last());
    let mut said = Vec::new();
    for c in [&mut x, &mut f] {
        c.gain(2);
        let answers = c.judge(&[w(Op::Deep("b", "x", Value::Int(1)), 2)]);
        said.push(answers.iter().map(|a| (a.reply.ask, a.code)).collect::<Vec<_>>());
    }
    same("the full copy's answer to a write below bytes", said[1].clone(), vec![(2, BAD_SHAPE)])?;
    same("the loaded copy's answer and the full copy's", said[0].clone(), said[1].clone())
}

/// Found at G2's review: a remove that took a row out leaves its place
/// with the remove's version, and a later remove of the key finds nothing
/// and answers that version (`judged-writes.4`). A copy loaded from a cut
/// that left the place out answered version 0, kept that, and cut other
/// bytes than a copy that replayed the log.
fn a_remove_of_a_removed_row_after_a_load_answers_and_cuts_as_before() -> Result<(), String> {
    let mut l = Copy::leader(&OPTS);
    let w = |op, number| W { part: "a".into(), row: "x".into(), op, stream: 11, number, before: number - 1, copy: 0 };
    l.write(&[w(Op::Set(Value::Int(1)), 1)], 10, None);
    l.write(&[w(Op::Remove, 2)], 11, None);
    let removed = Version::new(0, 2).unwrap_or(Version::ZERO);
    let mut x = loaded(&OPTS, &snapshot(&l, PIECE), PIECE)?;
    let mut f = follower(&OPTS, &l.log, l.last());
    // The remove again: a remove of nothing, logged with no change.
    let index = l.write(&[w(Op::Remove, 3)], 12, None).ok_or("the remove of nothing is logged")?;
    let e = l.log.last().cloned().ok_or("the log holds it")?;
    for c in [&mut x, &mut f] {
        c.apply_entry(&e, None);
        c.step(Input::Committed { index });
    }
    same_bytes("the loaded copy's snapshot and the full copy's", &snapshot(&x, PIECE), &snapshot(&f, PIECE))?;
    // Each leads and answers a copy of the remove from its kept answer.
    let mut said = Vec::new();
    for c in [&mut x, &mut f] {
        c.gain(2);
        let answers = c.judge(&[W { copy: 1, ..w(Op::Remove, 3) }]);
        said.push(answers.iter().map(|a| (a.reply.ask, a.code, a.version)).collect::<Vec<_>>());
    }
    same("the full copy's answer, the remove's version", said[1].clone(), vec![(3, 0, Some(removed))])?;
    same("the loaded copy's answer and the full copy's", said[0].clone(), said[1].clone())
}

fn a_load_in_pieces_of_any_size_is_the_same() -> Result<(), String> {
    let (_, f) = both(23, 60);
    let file = snapshot(&f, PIECE);
    for size in [
        Size { rows: 1, bytes: 1, places: 1, keys: 1 },
        Size { rows: 5, bytes: 1 << 20, places: 5, keys: u32::MAX },
        Size { rows: 1 << 20, bytes: 50, places: 1 << 20, keys: u32::MAX },
    ] {
        let x = loaded(&OPTS, &file, size)?;
        same(&format!("a load in pieces of {size:?}"), x.rows(), f.rows())?;
        same_bytes(&format!("a load in pieces of {size:?}, cut again"), &snapshot(&x, PIECE), &file)?;
    }
    Ok(())
}

fn a_load_into_a_group_with_rows_is_refused() -> Result<(), String> {
    let (_, f) = both(24, 20);
    let file = snapshot(&f, PIECE);
    let s = read(&file).map_err(|e| format!("{e:?}"))?;
    let mut x = history(25, 5);
    panics("a load into a group that holds rows", || {
        let _ = Load::begin(&mut x.g, &s);
    })
}

fn a_load_of_another_groups_snapshot_is_refused() -> Result<(), String> {
    let (_, f) = both(26, 20);
    let file = snapshot(&f, PIECE);
    let s = read(&file).map_err(|e| format!("{e:?}"))?;
    let mut x = Copy::new(&GroupOpts { group: 2, ..OPTS });
    panics("a load of another group's snapshot", || {
        let _ = Load::begin(&mut x.g, &s);
    })
}

fn an_install_keeps_the_log_after_its_index_and_term() -> Result<(), String> {
    let log = Span { first: 3, last: 20 };
    hold(keeps(Some(4), 4), "the log holds the snapshot's index with its term")?;
    same("the log kept after the install", installed(log, 12, true), Span { first: 13, last: 20 })
}

fn an_install_drops_the_whole_log_when_the_term_differs() -> Result<(), String> {
    hold(!keeps(Some(3), 4), "the log's entry at the index is of another term")?;
    same("the log after the install", installed(Span { first: 3, last: 20 }, 12, false), Span { first: 13, last: 12 })
}

fn an_install_drops_the_whole_log_when_no_entry_is_at_its_index() -> Result<(), String> {
    hold(!keeps(None, 4), "the log holds no entry at the index")?;
    same(
        "a short log after the install",
        installed(Span { first: 3, last: 9 }, 12, false),
        Span { first: 13, last: 12 },
    )?;
    same(
        "an empty log after the install",
        installed(Span { first: 1, last: 0 }, 12, false),
        Span { first: 13, last: 12 },
    )
}

const NONE: Keep<'static> = Keep { history: None, pins: &[] };

fn no_log_goes_before_a_snapshot_is_flushed() -> Result<(), String> {
    let t = Trim::new();
    same("the floor with no snapshot", t.floor(&NONE), 1)?;
    hold(!t.segment_goes(&NONE, 50, false), "a segment goes with no snapshot")
}

fn log_goes_only_below_the_flushed_snapshots_index() -> Result<(), String> {
    let mut t = Trim::new();
    t.written(100);
    same("the floor", t.floor(&NONE), 100)?;
    same("the newest snapshot", t.snapshot(), 100)
}

fn an_older_flush_never_moves_the_floor_back() -> Result<(), String> {
    let mut t = Trim::new();
    t.written(100);
    t.written(60);
    same("the floor after an older flush", t.floor(&NONE), 100)
}

fn the_history_window_holds_the_log_back() -> Result<(), String> {
    let mut t = Trim::new();
    t.written(100);
    same("the floor with the window at 40", t.floor(&Keep { history: Some(40), pins: &[] }), 40)?;
    same("the floor with the window past the snapshot", t.floor(&Keep { history: Some(140), pins: &[] }), 100)
}

fn a_reader_or_a_pin_holds_the_log_back() -> Result<(), String> {
    let mut t = Trim::new();
    t.written(100);
    same("the floor with readers at 70, 30 and 90", t.floor(&Keep { history: None, pins: &[70, 30, 90] }), 30)?;
    same("the floor with a reader past the snapshot", t.floor(&Keep { history: Some(50), pins: &[120] }), 50)
}

fn the_newest_segment_never_goes() -> Result<(), String> {
    let mut t = Trim::new();
    t.written(100);
    hold(!t.segment_goes(&NONE, 10, true), "the newest segment goes")
}

fn a_segment_goes_once_its_last_entry_is_below_the_floor() -> Result<(), String> {
    let mut t = Trim::new();
    t.written(100);
    hold(t.segment_goes(&NONE, 99, false), "a segment ending at 99 stays")?;
    hold(!t.segment_goes(&NONE, 100, false), "a segment ending at the snapshot's index goes")
}

fn a_segment_a_reader_needs_stays() -> Result<(), String> {
    let mut t = Trim::new();
    t.written(100);
    hold(!t.segment_goes(&Keep { history: None, pins: &[40] }, 60, false), "a segment a reader at 40 needs goes")?;
    hold(t.segment_goes(&Keep { history: None, pins: &[40] }, 39, false), "a segment below every reader stays")
}

fn the_newest_snapshot_and_one_being_written_stay() -> Result<(), String> {
    let mut t = Trim::new();
    t.written(100);
    hold(!t.snapshot_goes(&NONE, 100), "the newest snapshot goes")?;
    hold(!t.snapshot_goes(&NONE, 150), "a snapshot being written goes")
}

fn the_history_windows_snapshot_stays() -> Result<(), String> {
    let mut t = Trim::new();
    t.written(100);
    hold(!t.snapshot_goes(&Keep { history: Some(40), pins: &[] }, 40), "the history window's snapshot goes")
}

fn a_snapshot_a_pin_names_stays() -> Result<(), String> {
    let mut t = Trim::new();
    t.written(100);
    hold(!t.snapshot_goes(&Keep { history: None, pins: &[60] }, 60), "a snapshot a pin names goes")
}

fn an_older_snapshot_goes() -> Result<(), String> {
    let mut t = Trim::new();
    t.written(100);
    hold(t.snapshot_goes(&Keep { history: Some(40), pins: &[60] }, 50), "an older snapshot no one names stays")
}
