//! The take as a library (spec/DISK.md 2.3, 2.6, 2.11): `hold::Takes` on
//! the real disk, each server start a word of this process, and the root
//! read back with no server. The runner is `tests/takes.rs`; a row that
//! panics is red.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;

use ::io::disk::{Disk, Hooked, Op, RealDisk};
use ::io::hold::{hold_line, Says, Taken, Takes, Waits};
use ::io::lease::{Me, Record};
use ::io::naps::Pace;
use ::io::root;
use ::io::saves::{self, SavedRows};
use kernel::{Row as KRow, RowBody};
use wire::file::Header;
use wire::journal::{kind, put_entry, put_row, put_segment, Entry, Row as WireRow, Segment};
use wire::snapshot;
use wire::start::{read_start, Range, Saved, Table};
use wire::tape::Group;

use super::fault::{FaultDisk, Keep, Who, World};
use super::jr::{batch, taken_rows};
use super::{mark_table, take_table, who, Row, Scratch, DIALS};
use crate::check;

pub const TAKE_ROWS: &[(&str, Row)] = &[
    (
        "a_new_table_is_taken_at_hold_1_and_a_let_go_one_above_it_the_old_files_gone",
        a_new_table_is_taken_at_hold_1_and_a_let_go_one_above_it_the_old_files_gone,
    ),
    (
        "a_hold_whose_line_is_torn_or_whose_start_has_no_record_is_taken_above",
        a_hold_whose_line_is_torn_or_whose_start_has_no_record_is_taken_above,
    ),
    (
        "a_live_holder_makes_the_take_wait_and_says_its_address_until_it_lets_go",
        a_live_holder_makes_the_take_wait_and_says_its_address_until_it_lets_go,
    ),
    ("a_dead_start_s_side_files_go_with_the_old_holds", a_dead_start_s_side_files_go_with_the_old_holds),
    ("old_holds_and_starts_go_lowest_number_first", old_holds_and_starts_go_lowest_number_first),
    (
        "a_hold_made_at_the_same_number_stands_and_the_take_waits",
        a_hold_made_at_the_same_number_stands_and_the_take_waits,
    ),
    (
        "a_hold_made_above_before_the_second_list_wins_and_the_take_waits",
        a_hold_made_above_before_the_second_list_wins_and_the_take_waits,
    ),
    (
        "a_hold_made_above_at_group_1_before_its_second_list_leaves_no_start_below",
        a_hold_made_above_at_group_1_before_its_second_list_leaves_no_start_below,
    ),
    ("a_hold_made_above_as_a_start_is_written_beats_the_take", a_hold_made_above_as_a_start_is_written_beats_the_take),
    (
        "a_free_group_waits_until_the_id_is_kept_and_is_then_taken_alone",
        a_free_group_waits_until_the_id_is_kept_and_is_then_taken_alone,
    ),
    (
        "a_take_reads_nothing_before_its_hold_and_misses_no_line_written_as_it_judges",
        a_take_reads_nothing_before_its_hold_and_misses_no_line_written_as_it_judges,
    ),
    ("a_take_puts_nothing_in_a_folder_made_again_at_its_path", a_take_puts_nothing_in_a_folder_made_again_at_its_path),
    ("a_take_whose_folder_goes_begins_again", a_take_whose_folder_goes_begins_again),
    ("a_take_notes_a_kept_table_before_its_start_says_so", a_take_notes_a_kept_table_before_its_start_says_so),
    ("a_mark_writes_nothing_beside_another_start_s_hold", a_mark_writes_nothing_beside_another_start_s_hold),
    (
        "a_table_whose_folder_was_deleted_is_refused_and_none_made",
        a_table_whose_folder_was_deleted_is_refused_and_none_made,
    ),
    ("a_kept_table_whose_folder_goes_is_never_begun_anew", a_kept_table_whose_folder_goes_is_never_begun_anew),
    (
        "a_hold_or_a_record_that_does_not_read_breaks_its_table_alone",
        a_hold_or_a_record_that_does_not_read_breaks_its_table_alone,
    ),
    ("a_start_outlives_a_power_cut_after_the_take", a_start_outlives_a_power_cut_after_the_take),
    (
        "a_take_reads_what_the_start_names_and_a_missing_file_breaks_the_table",
        a_take_reads_what_the_start_names_and_a_missing_file_breaks_the_table,
    ),
    (
        "a_range_that_stops_short_of_its_end_is_missing_its_next_file",
        a_range_that_stops_short_of_its_end_is_missing_its_next_file,
    ),
    (
        "a_condemned_start_s_lines_are_refused_whoever_held_after_it",
        a_condemned_start_s_lines_are_refused_whoever_held_after_it,
    ),
    (
        "a_take_that_reads_its_candidate_s_first_entry_keeps_the_id",
        a_take_that_reads_its_candidate_s_first_entry_keeps_the_id,
    ),
    ("a_value_of_zeros_as_long_as_a_read_is_read_whole", a_value_of_zeros_as_long_as_a_read_is_read_whole),
    ("a_folder_two_names_share_is_refused_config_naming_both", a_folder_two_names_share_is_refused_config_naming_both),
    ("a_folder_deleted_since_leaves_its_id_to_another_table", a_folder_deleted_since_leaves_its_id_to_another_table),
    ("a_name_has_its_folder_and_two_names_never_share_one", a_name_has_its_folder_and_two_names_never_share_one),
    (
        "a_start_names_saved_rows_of_its_own_hold_and_the_lines_they_stand_for",
        a_start_names_saved_rows_of_its_own_hold_and_the_lines_they_stand_for,
    ),
    ("a_long_name_keeps_its_first_180_bytes_and_its_hash", a_long_name_keeps_its_first_180_bytes_and_its_hash),
];

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

const TABLE: &str = "orders";
const MEMBER: [u8; 16] = [7; 16];
const ID: [u8; 16] = [9; 16];

fn takes(root: &Path, word: u64, disk: Arc<dyn Disk>) -> Takes {
    let me = Me::read(&RealDisk).expect("this process");
    Takes {
        disk,
        root: root.to_path_buf(),
        word,
        member: MEMBER,
        me,
        dials: DIALS,
        apart: true,
        held: Arc::default(),
        noted: Arc::default(),
        naps: Arc::default(),
    }
}

/// A take of `TABLE`, by a start whose first log file is named, as its
/// journal names it before any `start` does (DISK 2.3 step 4).
fn take(t: &Takes) -> Result<Taken, String> {
    if !log_file(&t.root, t.word, 1).exists() {
        segment(&t.root, t.word, 1, &[]);
    }
    take_table(t, TABLE, &|| Some(1), &|_| {}).map_err(|e| format!("a take: {e}"))
}

fn folder(root: &Path, g: u16) -> PathBuf {
    root.join("data").join(TABLE).join(g.to_string())
}

fn names(root: &Path, g: u16) -> Vec<String> {
    let mut out: Vec<String> = fs::read_dir(folder(root, g))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    out.sort();
    out
}

fn start_of(n: u64, word: u64) -> String {
    format!("start-{n}-{word:016x}")
}

fn numbers(t: &Taken) -> Vec<u64> {
    t.holds.iter().map(|h| h.n).collect()
}

/// A record of this process in `data/#log/` for `word`: a live start.
fn record(root: &Path, word: u64, address: &str) {
    let me = Me::read(&RealDisk).expect("this process");
    let line = Record { who: me, epoch: 1, made: 1 }.start_line(address);
    let log = root.join("data").join("#log");
    fs::create_dir_all(&log).expect("data/#log");
    fs::write(log.join(format!("{word:016x}")), line).expect("a record");
}

/// The log file of `word` from chain `first`.
fn log_file(root: &Path, word: u64, first: u64) -> PathBuf {
    root.join("data").join("#log").join(format!("{word:016x}-{first}"))
}

/// Writes it: each row its group and, for an entry, its index; a hard row
/// (term 3, vote 1, commit 2) has none.
fn segment(root: &Path, word: u64, first: u64, rows: &[(Group, Option<u64>)]) {
    let mut out = Vec::new();
    put_segment(&mut out, &Segment { header: Header { epoch: word, member: MEMBER }, first, reserve: false });
    for (chain, (group, index)) in (first..).zip(rows) {
        match index {
            Some(index) => put_entry(&mut out, chain, group, &Entry { index: *index, term: 1, batch: None }),
            None => {
                let body: Vec<u8> = [3u64, 1, 2].iter().flat_map(|v| v.to_le_bytes()).collect();
                put_row(&mut out, &WireRow { kind: kind::TERM_VOTE, chain, group: *group, body: &body });
            }
        }
    }
    fs::create_dir_all(root.join("data").join("#log")).expect("data/#log");
    fs::write(log_file(root, word, first), out).expect("a segment");
}

fn chains(rows: &[KRow]) -> Vec<(u16, u64)> {
    rows.iter().map(|r| (r.group.group, r.chain)).collect()
}

fn let_go(t: &Takes, taken: &Taken, upto: u64) -> Result<(), String> {
    t.let_go(&taken.holds, upto).map_err(|e| format!("a let-go: {e}"))
}

/// A new table: `hold-1` and `start-1` in each group, no id. Let go, the
/// next take holds `hold-2`, and the old hold and `start` go.
fn a_new_table_is_taken_at_hold_1_and_a_let_go_one_above_it_the_old_files_gone() -> Result<(), String> {
    let root = Scratch::new();
    let a = takes(root.path(), 0xa, Arc::new(RealDisk));
    let ta = take(&a)?;
    check!(numbers(&ta) == [1, 1], "the first take holds {:?}", numbers(&ta));
    check!(taken_rows(&ta).is_empty() && ta.holds[0].start.table == Table::None, "a new table has rows or an id");
    for g in 0..2 {
        check!(
            names(root.path(), g) == ["hold-1", "start-1-000000000000000a"],
            "group {g}: {:?}",
            names(root.path(), g)
        );
    }
    let_go(&a, &ta, 0)?;
    let tb = take(&takes(root.path(), 0xb, Arc::new(RealDisk)))?;
    check!(numbers(&tb) == [2, 2], "the take after a let-go holds {:?}", numbers(&tb));
    for g in 0..2 {
        let left = names(root.path(), g);
        check!(left == ["hold-2", "start-2-000000000000000b"], "group {g} keeps old files: {left:?}");
    }
    Ok(())
}

/// Decided: a hold whose first line does not read whole is judged free: it
/// is made whole, so it is damaged, and names no holder to wait for. A hold
/// whose start has no record is free (DISK 2.2).
fn a_hold_whose_line_is_torn_or_whose_start_has_no_record_is_taken_above() -> Result<(), String> {
    let root = Scratch::new();
    for g in 0..2 {
        fs::create_dir_all(folder(root.path(), g)).map_err(|e| e.to_string())?;
    }
    let line = hold_line(0xa, 1);
    fs::write(folder(root.path(), 0).join("hold-1"), &line[..line.len() - 5]).map_err(|e| e.to_string())?;
    fs::write(folder(root.path(), 1).join("hold-4"), &line).map_err(|e| e.to_string())?;
    let t = take(&takes(root.path(), 0xb, Arc::new(RealDisk)))?;
    check!(numbers(&t) == [2, 5], "the take holds {:?}", numbers(&t));
    Ok(())
}

/// DISK 2.3 step 1: the side files a start that is gone left in a group's
/// folder go with the old holds; a live start's stay, as it may be about to
/// link one.
fn a_dead_start_s_side_files_go_with_the_old_holds() -> Result<(), String> {
    let root = Scratch::new();
    let r = root.path();
    let_go(&takes(r, 0xa, Arc::new(RealDisk)), &take(&takes(r, 0xa, Arc::new(RealDisk)))?, 0)?;
    record(r, 0xc, "127.0.0.1:4003");
    let side = |of: &str, word: u64| format!("{of}-{word:016x}.new");
    for name in [side("hold-2", 0xd), side("start-1", 0xd), side("hold-2", 0xc)] {
        fs::write(folder(r, 0).join(name), b"fero").map_err(|e| e.to_string())?;
    }
    take(&takes(r, 0xb, Arc::new(RealDisk)))?;
    let left = names(r, 0);
    check!(left == ["hold-2".into(), side("hold-2", 0xc), start_of(2, 0xb)], "group 0's folder holds {left:?}");
    Ok(())
}

/// `.18`, DISK 2.5: the old holds and `start` files go lowest number first.
/// A hung holder at a lower number that finds its hold gone, and none above
/// it yet, would take the table for its own.
fn old_holds_and_starts_go_lowest_number_first() -> Result<(), String> {
    let root = Scratch::new();
    let r = root.path();
    let a = takes(r, 0xa, Arc::new(RealDisk));
    let_go(&a, &take(&a)?, 0)?;
    for n in 2..=3 {
        fs::write(folder(r, 0).join(format!("hold-{n}")), hold_line(0xc, 1)).map_err(|e| e.to_string())?;
    }
    let gone: Arc<Mutex<Vec<String>>> = Arc::default();
    let g = Arc::clone(&gone);
    let hook = move |op: Op, path: &Path| -> io::Result<()> {
        if matches!(op, Op::RemoveFile) && path.exists() && path.parent().is_some_and(|p| p.ends_with("0")) {
            let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            lock(&g).push(name);
        }
        Ok(())
    };
    take(&takes(r, 0xb, Arc::new(Hooked { hook, free: None })))?;
    let mut gone = lock(&gone).clone();
    gone.retain(|n| !n.ends_with(".new"));
    check!(gone == [start_of(1, 0xa).as_str(), "hold-1", "hold-2", "hold-3"], "the files went as {gone:?}");
    Ok(())
}

/// A live holder: the take waits, says the holder's address, and takes
/// once it is let go; the wait's end is told too.
fn a_live_holder_makes_the_take_wait_and_says_its_address_until_it_lets_go() -> Result<(), String> {
    let root = Scratch::new();
    let a = takes(root.path(), 0xa, Arc::new(RealDisk));
    record(root.path(), 0xa, "127.0.0.1:4001");
    let ta = take(&a)?;
    let b = takes(root.path(), 0xb, Arc::new(RealDisk));
    let told: Arc<Mutex<Vec<Option<String>>>> = Arc::default();
    let t = Arc::clone(&told);
    let waiter = thread::spawn(move || take_table(&b, TABLE, &|| Some(1), &|w| lock(&t).push(w.map(|w| w.address))));
    while lock(&told).is_empty() {
        thread::yield_now();
    }
    check!(!waiter.is_finished(), "the take went on while its holder lives");
    let_go(&a, &ta, 0)?;
    let tb = waiter.join().map_err(|_| "the take panicked".to_string())?.map_err(|e| format!("a take: {e}"))?;
    check!(numbers(&tb) == [2, 2], "the take once let go holds {:?}", numbers(&tb));
    let told = lock(&told).clone();
    check!(told.first() == Some(&Some("127.0.0.1:4001".to_string())), "the holder's address is not told: {told:?}");
    check!(told.last() == Some(&None), "the wait's end is not told: {told:?}");
    Ok(())
}

/// `.2`: a take reads nothing of a group before it holds it. A writes its
/// lines and ends just as B judges it: B reads every one of them. Read before
/// the hold, B would miss them.
fn a_take_reads_nothing_before_its_hold_and_misses_no_line_written_as_it_judges() -> Result<(), String> {
    let root = Scratch::new();
    let r = root.path().to_path_buf();
    let (g0, g1) = (Group { resource: ID, group: 0 }, Group { resource: ID, group: 1 });
    let a = takes(&r, 0xa, Arc::new(RealDisk));
    record(&r, 0xa, "127.0.0.1:4001");
    let mut ta = take(&a)?;
    mark_table(&a, TABLE, &mut ta.holds, Table::Kept(ID)).map_err(|e| e.to_string())?;
    let (to, own) = (r.clone(), r.join("data/#log/000000000000000a"));
    let hook = move |_: Op, path: &Path| -> io::Result<()> {
        if path == own && own.exists() {
            segment(&to, 0xa, 1, &[(g0, Some(1)), (g1, None), (g0, Some(2))]);
            fs::remove_file(&own)?;
        }
        Ok(())
    };
    let tb = take(&takes(&r, 0xb, Arc::new(Hooked { hook, free: None })))?;
    // Each group's rows in chain order, group 0's first.
    check!(chains(&taken_rows(&tb)) == [(0, 1), (0, 3), (1, 2)], "the take read {:?}", chains(&taken_rows(&tb)));
    Ok(())
}

/// DISK 2.10, 2.14: a group free while group 0's `start` does not keep the
/// table's id waits for group 0's holder, and is taken alone once it does,
/// with its rows, group 0 left to its holder.
fn a_free_group_waits_until_the_id_is_kept_and_is_then_taken_alone() -> Result<(), String> {
    let root = Scratch::new();
    let r = root.path();
    let (g0, g1) = (Group { resource: ID, group: 0 }, Group { resource: ID, group: 1 });
    let a = takes(r, 0xa, Arc::new(RealDisk));
    record(r, 0xa, "127.0.0.1:4001");
    let mut ta = take(&a)?;
    mark_table(&a, TABLE, &mut ta.holds, Table::Candidate(ID)).map_err(|e| e.to_string())?;
    segment(r, 0xa, 1, &[(g0, Some(1)), (g1, Some(1))]);
    a.let_go(&ta.holds[1..], 2).map_err(|e| e.to_string())?;
    let b = takes(r, 0xb, Arc::new(RealDisk));
    segment(r, 0xb, 1, &[]);
    let (told, mut pace) = (Mutex::new(Vec::new()), Pace::default());
    let mut tries = || {
        lock(&told).clear();
        let waiting = |g, w: Option<Waits>| lock(&told).push((g, w.map(|w| w.address)));
        let says = Says { own_from: &|| Some(1), waiting: &waiting, mine: &|_| true, seen: &|_| None };
        b.take(TABLE, &[0, 1], &mut pace, says).map_err(|e| format!("a take: {e}"))
    };
    let at = Some("127.0.0.1:4001".to_string());
    check!(tries()?.is_none(), "a group is taken under an id that may not stand");
    check!(*lock(&told) == [(0, at.clone()), (1, at.clone())], "the groups wait for {:?}", lock(&told));
    mark_table(&a, TABLE, &mut ta.holds[..1], Table::Kept(ID)).map_err(|e| e.to_string())?;
    let tb = tries()?.ok_or("the free group is not taken")?;
    check!(*lock(&told) == [(0, at), (1, None)], "the groups wait for {:?}", lock(&told));
    let held: Vec<_> = tb.holds.iter().map(|h| (h.group, h.n, h.start.table)).collect();
    check!(held == [(1, 2, Table::Kept(ID))], "it holds {held:?}");
    check!(chains(&taken_rows(&tb)) == [(1, 2)], "the take read {:?}", chains(&taken_rows(&tb)));
    check!(a.looks([&ta.holds[0].eye]).unwrap_or(false), "group 0 is taken from its holder");
    Ok(())
}

/// A live start C makes `hold-<plant>` of group 0 just as this take comes
/// to the call `op` on `at`, and lets it go once the take waits: whether the
/// take had written a `start` by then, and the hold it took.
fn beaten(plant: u64, (op, at): (Op, &'static str)) -> Result<(Option<bool>, u64), String> {
    let root = Scratch::new();
    let r = root.path().to_path_buf();
    record(&r, 0xc, "127.0.0.1:4002");
    let planted = Arc::new(AtomicBool::new(false));
    let (p, to) = (Arc::clone(&planted), r.clone());
    let hook = move |called: Op, path: &Path| -> io::Result<()> {
        if called == op && path.ends_with(at) && !p.swap(true, Ordering::AcqRel) {
            fs::write(folder(&to, 0).join(format!("hold-{plant}")), hold_line(0xc, 1))?;
        }
        Ok(())
    };
    let b = takes(&r, 0xb, Arc::new(Hooked { hook, free: None }));
    let started = Mutex::new(None);
    let t = take_table(&b, TABLE, &|| Some(1), &|w| {
        let mut s = lock(&started);
        if w.is_some() && s.is_none() {
            *s = Some(names(&r, 0).iter().any(|n| n.starts_with("start-")));
            let line = format!("{}let-go 2 upto=0\n", hold_line(0xc, 1));
            let _ = fs::write(folder(&r, 0).join(format!("hold-{plant}")), line);
        }
    })
    .map_err(|e| format!("a take: {e}"))?;
    check!(planted.load(Ordering::Acquire), "no hold was planted");
    let n = t.holds[0].n;
    Ok((started.into_inner().unwrap_or_else(PoisonError::into_inner), n))
}

/// `.1`: a hold another start made at the number this take makes stands;
/// the take waits for it, and takes above it once it is let go.
fn a_hold_made_at_the_same_number_stands_and_the_take_waits() -> Result<(), String> {
    let got = beaten(1, (Op::HardLink, "0/hold-1"))?;
    check!(got == (Some(false), 2), "the take wrote a start, or held {:?}, under another's hold-1: {got:?}", got.1);
    Ok(())
}

/// `.13`: a live start's hold made above this take's between its make
/// and its second list wins: the take closes its file and waits, with no
/// read and no `start` written.
fn a_hold_made_above_before_the_second_list_wins_and_the_take_waits() -> Result<(), String> {
    let got = beaten(2, (Op::HardLink, "0/hold-1"))?;
    check!(got == (Some(false), 3), "the take went on below a live hold-2: {got:?}");
    Ok(())
}

/// `.13` at group 1, whose make no other look of the take follows before its
/// `start`: a hold made above it there wins too. No `start` is written below
/// it, and both groups are taken again, above.
fn a_hold_made_above_at_group_1_before_its_second_list_leaves_no_start_below() -> Result<(), String> {
    let root = Scratch::new();
    let r = root.path().to_path_buf();
    record(&r, 0xc, "127.0.0.1:4002");
    let (planted, started) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
    let (p, s, to) = (Arc::clone(&planted), Arc::clone(&started), r.clone());
    let hook = move |called: Op, path: &Path| -> io::Result<()> {
        if called == Op::HardLink && path.ends_with("1/hold-1") && !p.swap(true, Ordering::AcqRel) {
            fs::write(folder(&to, 1).join("hold-2"), hold_line(0xc, 1))?;
        }
        if called == Op::Rename && path.ends_with("1/start-1-000000000000000b.new") {
            s.store(true, Ordering::Release);
        }
        Ok(())
    };
    let t = take(&takes(&r, 0xb, Arc::new(Hooked { hook, free: None })))?;
    check!(planted.load(Ordering::Acquire), "no hold was planted");
    check!(!started.load(Ordering::Acquire), "the take wrote a start below a live hold-2");
    check!(numbers(&t) == [2, 3], "the take holds {:?}, not 2 and 3", numbers(&t));
    Ok(())
}

/// DISK 2.3 step 5: the look after the `start` files are written. A live
/// start took this one for hung and made `hold-2` as it wrote group 1's:
/// the take gives way, and takes above it once it is let go.
fn a_hold_made_above_as_a_start_is_written_beats_the_take() -> Result<(), String> {
    let got = beaten(2, (Op::Rename, "1/start-1-000000000000000b.new"))?;
    check!(got == (Some(true), 3), "the take went on below a live hold-2: {got:?}");
    Ok(())
}

/// `.13`: B's take of a table let go at `hold-2`, and its write of the
/// table's id, by path are `hold-3` and `start-3`. At each of their disk
/// calls in turn the table's folder is deleted and a live start C takes it
/// anew at `hold-1`: B puts nothing in C's folder, takes nothing out of it,
/// and does not hold the table beside C.
fn a_take_puts_nothing_in_a_folder_made_again_at_its_path() -> Result<(), String> {
    let mut at = 0;
    while made_again(at)? {
        at += 1;
    }
    check!(at > 40, "a take and a mark made {at} calls");
    Ok(())
}

/// One run of it, the folder deleted and made again at B's call `at`: false
/// once B makes no such call.
fn made_again(at: usize) -> Result<bool, String> {
    let root = Scratch::new();
    let r = root.path().to_path_buf();
    for word in [0xa, 0xb] {
        let a = takes(&r, word, Arc::new(RealDisk));
        let_go(&a, &take(&a)?, 0)?;
    }
    record(&r, 0xc, "127.0.0.1:4002");
    let c = takes(&r, 0xc, Arc::new(RealDisk));
    segment(&r, 0xc, 1, &[]);
    segment(&r, 0xd, 1, &[]);
    let taken: Arc<Mutex<Option<Taken>>> = Arc::default();
    let (calls, told) = (AtomicUsize::new(0), Arc::new(AtomicBool::new(false)));
    let (hook_c, hook_taken, hook_told) = (c.clone(), Arc::clone(&taken), Arc::clone(&told));
    let hook = move |_: Op, _: &Path| -> io::Result<()> {
        if hook_told.load(Ordering::Acquire) {
            return Err(io::Error::other("the row's end"));
        }
        if calls.fetch_add(1, Ordering::AcqRel) == at {
            fs::remove_dir_all(hook_c.root.join("data").join(TABLE))?;
            *lock(&hook_taken) = Some(take(&hook_c).map_err(io::Error::other)?);
        }
        Ok(())
    };
    let b = takes(&r, 0xd, Arc::new(Hooked { hook, free: None }));
    // Told that C holds the table, B has nothing more to do.
    let mut tb = take_table(&b, TABLE, &|| Some(1), &|w| told.store(w.is_some(), Ordering::Release)).ok();
    if let Some(tb) = &mut tb {
        let _ = mark_table(&b, TABLE, &mut tb.holds, Table::Candidate(ID));
    }
    let Some(tc) = lock(&taken).take() else { return Ok(false) };
    for g in 0..2 {
        let left = names(&r, g);
        check!(left == ["hold-1", "start-1-000000000000000c"], "call {at}: group {g} of C's folder holds {left:?}");
    }
    let holds = |t: &Taken| c.looks(t.holds.iter().map(|h| &h.eye)).unwrap_or(false);
    check!(holds(&tc), "call {at}: C lost the table it took");
    check!(!tb.as_ref().is_some_and(holds), "call {at}: two servers hold the table");
    Ok(true)
}

/// DISK 2.3 step 1: a table's folder deleted at any disk call of its take,
/// or of the write of its id, is the table's loss alone: the take begins
/// again and no error comes of it, which would stop the server.
fn a_take_whose_folder_goes_begins_again() -> Result<(), String> {
    for at in 0.. {
        let root = Scratch::new();
        let r = root.path().to_path_buf();
        segment(&r, 0xb, 1, &[]);
        let calls = Arc::new(AtomicUsize::new(0));
        let (n, own) = (Arc::clone(&calls), r.join("data").join(TABLE));
        let hook = move |_: Op, _: &Path| -> io::Result<()> {
            if n.fetch_add(1, Ordering::AcqRel) == at && own.exists() {
                fs::remove_dir_all(&own)?;
            }
            Ok(())
        };
        let b = takes(&r, 0xb, Arc::new(Hooked { hook, free: None }));
        let mut tb = take_table(&b, TABLE, &|| Some(1), &|_| {}).map_err(|e| format!("call {at}: the take: {e}"))?;
        let marked =
            mark_table(&b, TABLE, &mut tb.holds, Table::Candidate(ID)).map_err(|e| format!("call {at}: {e}"))?;
        let stands = names(&r, 0).contains(&String::from("hold-1"));
        check!(marked || !stands, "call {at}: the id is not written beside a hold that stands");
        if calls.load(Ordering::Acquire) <= at {
            check!(at > 40, "a take and a mark made {at} calls");
            break;
        }
    }
    Ok(())
}

/// The table let go with its id kept, as a stopped server leaves it.
fn kept_table(r: &Path) -> Result<(), String> {
    let a = takes(r, 0xa, Arc::new(RealDisk));
    let mut ta = take(&a)?;
    check!(mark_table(&a, TABLE, &mut ta.holds, Table::Kept(ID)).unwrap_or(false), "the id is not kept");
    let_go(&a, &ta, 0)
}

/// DISK 2.9, "What a root remembers": a table marked kept that has no note,
/// as in a root an older fero made, is noted by its next take, before a
/// `start` of that take says the id is kept.
fn a_take_notes_a_kept_table_before_its_start_says_so() -> Result<(), String> {
    let root = Scratch::new();
    let note = root.path().join("data").join("#held").join(TABLE);
    kept_table(root.path())?;
    fs::remove_file(&note).map_err(|e| e.to_string())?;
    let (at, late) = (note.clone(), Arc::new(AtomicUsize::new(0)));
    let l = Arc::clone(&late);
    let hook = move |op: Op, path: &Path| -> io::Result<()> {
        let start = path.file_name().is_some_and(|n| n.to_string_lossy().starts_with("start-"));
        if op == Op::Rename && start && !at.exists() {
            l.fetch_add(1, Ordering::AcqRel);
        }
        Ok(())
    };
    let _ = take(&takes(root.path(), 0xb, Arc::new(Hooked { hook, free: None })))?;
    check!(fs::read(&note).is_ok_and(|id| id == ID), "the note is not made");
    check!(late.load(Ordering::Acquire) == 0, "a start is written before the note");
    Ok(())
}

/// DISK 2.9: the folder of a table A holds is deleted, and B takes the
/// table anew: its holds have the names A's had. A's mark finds holds that
/// are not its own: it writes no `start` beside them, and the table is lost.
fn a_mark_writes_nothing_beside_another_start_s_hold() -> Result<(), String> {
    let root = Scratch::new();
    let r = root.path();
    let a = takes(r, 0xa, Arc::new(RealDisk));
    let mut ta = take(&a)?;
    fs::remove_dir_all(r.join("data").join(TABLE)).map_err(|e| e.to_string())?;
    let _b = take(&takes(r, 0xb, Arc::new(RealDisk)))?;
    let rows = saved_rows(r, 0xa, 1, 1, 1);
    let before = tree(r);
    let marked = mark_table(&a, TABLE, &mut ta.holds, Table::Candidate(ID)).map_err(|e| e.to_string())?;
    check!(!marked, "A marks a table it lost");
    let named = a.saved(TABLE, &mut ta.holds[0], &rows, (1, 1)).map_err(|e| e.to_string())?;
    check!(!named, "A names saved rows of a table it lost");
    check!(tree(r) == before, "A's mark left {:?}, not {before:?}", tree(r));
    Ok(())
}

/// Every name in the table's folder and its groups'.
fn tree(r: &Path) -> Vec<String> {
    let own: Vec<String> = RealDisk.list(&r.join("data").join(TABLE)).unwrap_or_default();
    own.into_iter().chain((0..2).flat_map(|g| names(r, g))).collect()
}

/// DISK 2.3, "A deleted folder": a root that held a copy of a table takes
/// it no more once its folder was deleted, or lacks a group's folder, its
/// holds or its `start`s: the table is broken, in words that name what is
/// not there and what to do, and nothing is made there. Another table is
/// taken, and so is this one under a `data/` made anew.
fn a_table_whose_folder_was_deleted_is_refused_and_none_made() -> Result<(), String> {
    let files = [("1", "/1"), ("0/hold-1", "/0/hold-*"), ("1/start-1-000000000000000a", "/1/start-*")];
    for (gone, named) in [("", "")].into_iter().chain(files) {
        let root = Scratch::new();
        let r = root.path();
        kept_table(r)?;
        let path = r.join("data").join(TABLE).join(gone);
        if path.is_dir() { fs::remove_dir_all(&path) } else { fs::remove_file(&path) }.map_err(|e| e.to_string())?;
        let (b, before) = (takes(r, 0xb, Arc::new(RealDisk)), tree(r));
        let why = match take(&b) {
            Ok(t) => return Err(format!("{gone:?} deleted: the table is held at {:?}", numbers(&t))),
            Err(why) => why,
        };
        let named = format!("data/orders{named} is not there");
        for word in ["journal-unreadable", &named, "from a backup", "servers with folders of their own", "every table"]
        {
            check!(why.contains(word), "{gone:?} deleted: the refusal does not say {word:?}: {why}");
        }
        check!(!why.contains("broken"), "{gone:?} deleted: the line that calls the table broken says it again: {why}");
        check!(tree(r) == before, "{gone:?} deleted: the refused take left {:?}", tree(r));
        take_table(&b, "people", &|| Some(1), &|_| {}).map_err(|e| format!("another table: {e}"))?;
        fs::remove_dir_all(r.join("data")).map_err(|e| e.to_string())?;
        let t = take(&takes(r, 0xc, Arc::new(RealDisk)))?;
        check!(numbers(&t) == [1, 1], "a data/ made anew: held at {:?}", numbers(&t));
    }
    Ok(())
}

/// The same, the folder or every file in it deleted at each disk call of a
/// take in turn, as an `rm -rf` under way meets it: the take is refused, or
/// holds the table with its id. It never holds one begun anew.
fn a_kept_table_whose_folder_goes_is_never_begun_anew() -> Result<(), String> {
    for whole in [true, false] {
        for at in 0.. {
            let root = Scratch::new();
            let r = root.path().to_path_buf();
            kept_table(&r)?;
            segment(&r, 0xb, 1, &[]);
            let calls = Arc::new(AtomicUsize::new(0));
            let (n, own) = (Arc::clone(&calls), r.join("data").join(TABLE));
            let hook = move |_: Op, _: &Path| -> io::Result<()> {
                if n.fetch_add(1, Ordering::AcqRel) != at {
                    return Ok(());
                }
                if whole {
                    return fs::remove_dir_all(&own);
                }
                for g in 0..2 {
                    for file in fs::read_dir(own.join(g.to_string()))? {
                        fs::remove_file(file?.path())?;
                    }
                }
                Ok(())
            };
            match take(&takes(&r, 0xb, Arc::new(Hooked { hook, free: None }))) {
                Ok(t) => {
                    let ids: Vec<Table> = t.holds.iter().map(|h| h.start.table).collect();
                    check!(ids == [Table::Kept(ID); 2], "call {at}, whole {whole}: held anew: {ids:?}");
                }
                Err(e) => {
                    check!(e.contains(" is not there"), "call {at}, whole {whole}: {e}");
                }
            }
            if calls.load(Ordering::Acquire) <= at {
                break;
            }
        }
    }
    Ok(())
}

/// DISK 2.3, "A broken table stops alone": the highest hold, its start's
/// record or the hold of the newest `start` cannot be read, as on a bad
/// sector. The take is refused, naming the file; it does not fail with the
/// disk's error, which would stop the server, and another table is taken.
fn a_hold_or_a_record_that_does_not_read_breaks_its_table_alone() -> Result<(), String> {
    for bad in ["data/orders/0/hold-2", "data/#log/000000000000000c", "data/orders/0/hold-1"] {
        let root = Scratch::new();
        let r = root.path();
        kept_table(r)?;
        // A taker that ended before it wrote a `start`.
        fs::write(folder(r, 0).join("hold-2"), hold_line(0xc, 1)).map_err(|e| e.to_string())?;
        // A folder at its name reads as an error, as a bad sector does.
        let path = r.join(bad);
        let _ = fs::remove_file(&path);
        fs::create_dir(&path).map_err(|e| e.to_string())?;
        let b = takes(r, 0xb, Arc::new(RealDisk));
        let why = take(&b).err().ok_or_else(|| format!("{bad} does not read, and the table is held"))?;
        let named = why.contains("journal-unreadable") && why.contains(&*path.to_string_lossy());
        check!(named, "{bad} does not read: {why}");
        take_table(&b, "people", &|| Some(1), &|_| {}).map_err(|e| format!("another table: {e}"))?;
    }
    Ok(())
}

/// `.16`: a `start` is written whole and flushed before the take goes on,
/// so a power cut right after the take keeps it.
fn a_start_outlives_a_power_cut_after_the_take() -> Result<(), String> {
    let root = Scratch::new();
    let world = World::new();
    let d = FaultDisk::new(who(41), &world);
    d.track();
    // As the server start does before any take: `data/` in the root, flushed.
    root::make(&*d, root.path()).map_err(|e| e.to_string())?;
    let _ = take(&takes(root.path(), 0xa, Arc::clone(&d) as Arc<dyn Disk>))?;
    d.power_cut_now(Keep::Nothing);
    let after = FaultDisk::after(&d, Who { boot: "boot-b".into(), ..who(42) });
    for g in 0..2 {
        let bytes = after.read_small(&folder(root.path(), g).join("start-1-000000000000000a"));
        let read = bytes.ok().and_then(|b| read_start(&b).ok());
        check!(read.is_some_and(|s| s.hold == 1), "group {g}'s start is lost or torn by a power cut after the take");
    }
    Ok(())
}

/// `.17`: a taker reads the ranges the newest `start` names and its
/// holder's lines from where they begin to its let-go line; the lines
/// before and after count for nothing. The take keeps the table's id and
/// the term from the rows, a reader with no server reads the same rows,
/// and a file the `start` names, deleted, breaks the table.
fn a_take_reads_what_the_start_names_and_a_missing_file_breaks_the_table() -> Result<(), String> {
    let root = Scratch::new();
    let r = root.path();
    let (g0, g1) = (Group { resource: ID, group: 0 }, Group { resource: ID, group: 1 });
    let a = takes(r, 0xa, Arc::new(RealDisk));
    // A's own lines begin at chain 2: chain 1 was queued before its take.
    let mut ta = take_table(&a, TABLE, &|| Some(2), &|_| {}).map_err(|e| format!("a take: {e}"))?;
    mark_table(&a, TABLE, &mut ta.holds, Table::Kept(ID)).map_err(|e| e.to_string())?;
    let other = Group { resource: [1; 16], group: 0 };
    segment(r, 0xa, 1, &[(g0, Some(1)), (g0, Some(1)), (other, Some(1)), (g1, None), (g0, Some(2))]);
    let_go(&a, &ta, 4)?;
    let b = takes(r, 0xb, Arc::new(RealDisk));
    let tb = take(&b)?;
    check!(chains(&taken_rows(&tb)) == [(0, 2), (1, 4)], "the take read {:?}", chains(&taken_rows(&tb)));
    let (s0, s1) = (&tb.holds[0].start, &tb.holds[1].start);
    check!(s0.table == Table::Kept(ID), "the table's id is not kept: {:?}", s0.table);
    check!(s0.ranges == [Range { word: 0xa, lo: 2, hi: 4 }], "group 0's start names {:?}", s0.ranges);
    check!((s1.term, s1.vote) == (3, 1), "group 1's term and vote are {:?}", (s1.term, s1.vote));
    let read = root::read(&RealDisk, r, TABLE).map_err(|e| e.to_string())?;
    check!(chains(&read) == [(0, 2), (1, 4)], "the reader with no server read {:?}", chains(&read));
    check!(
        taken_rows(&tb).iter().all(|row| !matches!(row.body, RowBody::Entry { index: 2, .. })),
        "a line past the let-go"
    );
    // B let go having written nothing: its own range is empty.
    let_go(&b, &tb, 0)?;
    let c = takes(r, 0xc, Arc::new(RealDisk));
    let tc = take(&c)?;
    check!(
        chains(&taken_rows(&tc)) == [(0, 2), (1, 4)],
        "the take after an empty let-go read {:?}",
        chains(&taken_rows(&tc))
    );
    let_go(&c, &tc, 0)?;
    fs::remove_file(r.join("data").join("#log").join("000000000000000a-1")).map_err(|e| e.to_string())?;
    let broken = take_table(&takes(r, 0xd, Arc::new(RealDisk)), TABLE, &|| Some(1), &|_| {});
    check!(
        broken.as_ref().is_err_and(|e| e.to_string().contains("a-2 is not there")),
        "the table is not broken: {broken:?}"
    );
    check!(root::read(&RealDisk, r, TABLE).is_err(), "the reader with no server reads a table whose file is gone");
    Ok(())
}

/// DISK 2.7: a `start` names the saved rows of its own hold, whose mark is
/// one of the hold's own lines, with the term and vote they were cut at and
/// the higher commit, and no others. A later take reads the lines past the
/// mark alone, and still names, with their files, the ones the rows stand
/// for: those of the range the mark is in and of each before it.
fn a_start_names_saved_rows_of_its_own_hold_and_the_lines_they_stand_for() -> Result<(), String> {
    let root = Scratch::new();
    let r = root.path();
    let g0 = Group { resource: ID, group: 0 };
    let a = takes(r, 0xa, Arc::new(RealDisk));
    let mut ta = take_table(&a, TABLE, &|| Some(2), &|_| {}).map_err(|e| format!("a take: {e}"))?;
    check!(mark_table(&a, TABLE, &mut ta.holds, Table::Kept(ID)).unwrap_or(false), "the id is not kept");
    segment(r, 0xa, 1, &[(g0, Some(1)), (g0, Some(1)), (g0, None)]);
    let n = ta.holds[0].n;
    let before = ta.holds[0].start.clone();
    for (n, mark) in [(n, 0), (n + 1, 3)] {
        let named = a.saved(TABLE, &mut ta.holds[0], &saved_rows(r, 0xa, n, 1, mark), (3, 1));
        check!(!named.map_err(|e| e.to_string())?, "a save of hold {n} at line {mark} is named");
    }
    check!(ta.holds[0].start == before, "its start is {:?}", ta.holds[0].start);
    let rows = saved_rows(r, 0xa, n, 1, 3);
    check!(a.saved(TABLE, &mut ta.holds[0], &rows, (3, 1)).unwrap_or(false), "its own save is not named");
    let s = fs::read(folder(r, 0).join(start_of(n, 0xa))).ok().and_then(|b| read_start(&b).ok()).ok_or("its start")?;
    check!((s.saved, s.term, s.vote, s.commit) == (Some(rows.file), 3, 1, 1), "its start is {s:?}");
    let_go(&a, &ta, 3)?;

    let b = takes(r, 0xb, Arc::new(RealDisk));
    let mut tb = take(&b)?;
    let lines = |t: &Taken| {
        // The last is the take's own, with no line yet.
        let files = t.logs[0].files.iter().map(|f| f.lines).filter(|r| r.lo <= r.hi).collect::<Vec<_>>();
        (chains(&taken_rows(t)), t.holds[0].start.ranges.clone(), files)
    };
    let own = Range { word: 0xa, lo: 2, hi: 3 };
    check!(lines(&tb) == (vec![], vec![own], vec![own]), "a take at the mark: {:?}", lines(&tb));
    segment(r, 0xb, 1, &[(g0, Some(2)), (g0, None), (g0, Some(3))]);
    let rows = saved_rows(r, 0xb, tb.holds[0].n, 2, 2);
    check!(b.saved(TABLE, &mut tb.holds[0], &rows, (3, 1)).unwrap_or(false), "B's save is not named");
    let_go(&b, &tb, 3)?;
    let c = takes(r, 0xc, Arc::new(RealDisk));
    let mut tc = take(&c)?;
    let all = vec![own, Range { word: 0xb, lo: 1, hi: 3 }];
    check!(lines(&tc) == (vec![(0, 3)], all.clone(), all.clone()), "a take past the mark: {:?}", lines(&tc));

    // Saved rows that came from another server stand at the line before C's
    // first: no take after them reads an older line, whoever wrote none since.
    let rows = saved_rows(r, 0xc, tc.holds[0].n, 9, 0);
    check!(c.saved(TABLE, &mut tc.holds[0], &rows, (3, 1)).unwrap_or(false), "the rows that came are not named");
    let_go(&c, &tc, 0)?;
    let all = [all, vec![Range { word: 0xc, lo: 1, hi: 0 }]].concat();
    for word in [0xd, 0xe] {
        let t = takes(r, word, Arc::new(RealDisk));
        let taken = take(&t)?;
        let (rows, named, _) = lines(&taken);
        check!((&rows, &named) == (&vec![], &all), "{word:x}'s take after rows that came: {rows:?} {named:?}");
        let_go(&t, &taken, 0)?;
    }
    Ok(())
}

/// A saved rows file of group 0 with no row, by hold `n` of `word`, at entry
/// `index` with mark `mark`.
fn saved_rows(root: &Path, word: u64, n: u64, index: u64, mark: u64) -> SavedRows {
    let file = Saved { hold: n, word, index, term: 1 };
    save_file(&folder(root, 0), MEMBER, Group { resource: ID, group: 0 }, file, mark)
}

/// The saved rows file `file` of `group`, whose folder is `folder`, in the
/// root `member`, with no row and the mark `mark`.
pub fn save_file(folder: &Path, member: [u8; 16], group: Group, file: Saved, mark: u64) -> SavedRows {
    let head = snapshot::Head {
        header: Header { epoch: file.word, member },
        own: snapshot::Own { mark, term: 3, vote: 1 },
        group,
        index: file.index,
        term: file.term,
        offset: 0,
        voters: &[],
        learners: &[],
        config_at: 0,
        cursor: &[(0, wire::Version::ZERO)],
    };
    let mut bytes = Vec::new();
    let w = snapshot::Writer::new(&mut bytes, &head);
    let sealed = w.end(&mut bytes, [], &snapshot::Tables::default());
    snapshot::seal(&mut bytes, &sealed);
    let path = folder.join("rows").join(saves::name(&file));
    fs::create_dir_all(path.parent().expect("rows/")).expect("rows/");
    fs::write(&path, &bytes).expect("the saved rows");
    SavedRows { group, file, path, mark, offset: 0, bytes: bytes.len() as u64 }
}

/// DISK 2.3, "A missing file": rows that stop, with nothing after them,
/// before the place where the range or the next file says they end mean the
/// file after them is gone, and the table is broken. A's lines are in three
/// files, and it let go at chain 6: the last one is deleted, or the one in
/// the middle.
fn a_range_that_stops_short_of_its_end_is_missing_its_next_file() -> Result<(), String> {
    let g = Group { resource: ID, group: 0 };
    for gone in [5, 3] {
        let root = Scratch::new();
        let r = root.path();
        let a = takes(r, 0xa, Arc::new(RealDisk));
        let mut ta = take(&a)?;
        mark_table(&a, TABLE, &mut ta.holds, Table::Kept(ID)).map_err(|e| e.to_string())?;
        for first in [1, 3, 5] {
            segment(r, 0xa, first, &[(g, Some(first)), (g, Some(first + 1))]);
        }
        let_go(&a, &ta, 6)?;
        fs::remove_file(log_file(r, 0xa, gone)).map_err(|e| e.to_string())?;
        let said = take(&takes(r, 0xb, Arc::new(RealDisk))).err().unwrap_or_default();
        let named = said.contains(&format!("a-{gone} is not there"));
        check!(named, "the file from chain {gone} is gone, and the take says {said:?}");
    }
    Ok(())
}

/// `journal.12`, DISK 2.3 step 3: a take refuses the table when a start
/// whose lines it would read is marked condemned, here one before the last
/// holder: that one wrote a `start` that names those lines, or was killed
/// before it wrote one.
fn a_condemned_start_s_lines_are_refused_whoever_held_after_it() -> Result<(), String> {
    for wrote in [true, false] {
        let root = Scratch::new();
        let r = root.path();
        let a = takes(r, 0xa, Arc::new(RealDisk));
        let mut ta = take(&a)?;
        mark_table(&a, TABLE, &mut ta.holds, Table::Kept(ID)).map_err(|e| e.to_string())?;
        batches(r, 0xa, 1, &[100], 0);
        let_go(&a, &ta, 1)?;
        if wrote {
            let b = takes(r, 0xb, Arc::new(RealDisk));
            let_go(&b, &take(&b)?, 0)?;
        } else {
            fs::write(folder(r, 0).join("hold-2"), hold_line(0xb, 1)).map_err(|e| e.to_string())?;
        }
        fs::write(r.join("data/#log/000000000000000a-condemned"), b"").map_err(|e| e.to_string())?;
        let said = take(&takes(r, 0xc, Arc::new(RealDisk))).err().unwrap_or_default();
        check!(said.contains("dir-condemned"), "a start written after it: {wrote}; the take says {said:?}");
    }
    Ok(())
}

/// A log file of `word` from chain `first`: group 0's entries, each with a
/// batch as long as its place in `lens` says, then zeros to `room`.
fn batches(root: &Path, word: u64, first: u64, lens: &[usize], room: usize) {
    let g = Group { resource: ID, group: 0 };
    let mut out = Vec::new();
    put_segment(&mut out, &Segment { header: Header { epoch: word, member: MEMBER }, first, reserve: false });
    for (n, len) in (first..).zip(lens) {
        put_entry(&mut out, n, &g, &Entry { index: n, term: 1, batch: Some(&batch(g, n, 1, *len, 0)) });
    }
    out.resize(room.max(out.len()), 0);
    fs::create_dir_all(root.join("data").join("#log")).expect("data/#log");
    fs::write(log_file(root, word, first), out).expect("a segment");
}

/// DISK 2.9: a take that reads its candidate's first entry marks the id
/// kept in every group's `start`, so the opener asks the store nothing
/// more. With no entry the id stays a candidate.
fn a_take_that_reads_its_candidate_s_first_entry_keeps_the_id() -> Result<(), String> {
    for (upto, want) in [(0, Table::Candidate(ID)), (1, Table::Kept(ID))] {
        let root = Scratch::new();
        let r = root.path();
        let a = takes(r, 0xa, Arc::new(RealDisk));
        let mut ta = take(&a)?;
        mark_table(&a, TABLE, &mut ta.holds, Table::Candidate(ID)).map_err(|e| e.to_string())?;
        batches(r, 0xa, 1, &[100], 0);
        let_go(&a, &ta, upto)?;
        let tb = take(&takes(r, 0xb, Arc::new(RealDisk)))?;
        let marks: Vec<Table> = tb.holds.iter().map(|h| h.start.table).collect();
        check!(marks == [want; 2], "let go at chain {upto}, the next take marks {marks:?}");
    }
    Ok(())
}

/// A log file is made ahead with zeros, and a take that knows where its
/// range ends reads each file to its first piece of zeros. A value may hold
/// as many: a batch of 1 MiB of zeros, a file's first row or a later one, is
/// read whole, and so are the rows after it. The file rolls at chain 2.
fn a_value_of_zeros_as_long_as_a_read_is_read_whole() -> Result<(), String> {
    for long in 1..=3 {
        let root = Scratch::new();
        let r = root.path();
        let a = takes(r, 0xa, Arc::new(RealDisk));
        let mut ta = take(&a)?;
        mark_table(&a, TABLE, &mut ta.holds, Table::Kept(ID)).map_err(|e| e.to_string())?;
        let len = |n| if n == long { 1 << 20 } else { 100 };
        batches(r, 0xa, 1, &[len(1)], 2 << 20);
        batches(r, 0xa, 2, &[len(2), len(3)], 2 << 20);
        let_go(&a, &ta, 3)?;
        let got = take(&takes(r, 0xb, Arc::new(RealDisk)))?;
        check!(
            chains(&taken_rows(&got)) == [(0, 1), (0, 2), (0, 3)],
            "long row {long}: the take read {:?}",
            chains(&taken_rows(&got))
        );
        let read = root::read(&RealDisk, r, TABLE).map_err(|e| e.to_string())?;
        check!(read == taken_rows(&got), "long row {long}: the reader with no server read other rows");
    }
    Ok(())
}

/// The take's time over a log of about 64 MiB of one table's rows (DISK
/// 2.3, the take against today's restart): entries with an empty batch,
/// each checked under its checksum as boot checks it, the two groups in
/// turn. Each round a new server start takes the table from the last one,
/// let go; the page cache is warm. The times in microseconds: each
/// take's, then each read with no server's.
pub fn timed_take_of_64_mib(rounds: u64) -> (Vec<u64>, Vec<u64>) {
    let root = Scratch::new();
    let r = root.path();
    let a = takes(r, 0xa, Arc::new(RealDisk));
    let mut ta = take(&a).expect("a take");
    mark_table(&a, TABLE, &mut ta.holds, Table::Kept(ID)).expect("a mark");
    let mut out = Vec::new();
    put_segment(&mut out, &Segment { header: Header { epoch: 0xa, member: MEMBER }, first: 1, reserve: false });
    let (mut chain, mut index) = (1u64, [0u64; 2]);
    while out.len() < 64 << 20 {
        let g = u16::try_from(chain % 2).unwrap_or(0);
        index[usize::from(g)] += 1;
        let mut batch = Vec::new();
        wire::batch::begin(&mut batch);
        let head = wire::batch::Head { resource: ID, group: g, term: 1, base: index[usize::from(g)], time: 1 };
        wire::batch::seal(&mut batch, &head, 0).expect("a batch");
        let e = Entry { index: index[usize::from(g)], term: 1, batch: Some(&batch) };
        put_entry(&mut out, chain, &Group { resource: ID, group: g }, &e);
        chain += 1;
    }
    let log = r.join("data").join("#log");
    fs::create_dir_all(&log).expect("data/#log");
    fs::write(log.join("000000000000000a-1"), &out).expect("a segment");
    let_go(&a, &ta, chain - 1).expect("a let-go");
    let (mut taking, mut reading) = (Vec::new(), Vec::new());
    let us = |at: std::time::Instant| u64::try_from(at.elapsed().as_micros()).unwrap_or(u64::MAX);
    for word in (0xb..).take(usize::try_from(rounds).unwrap_or(0)) {
        let t = takes(r, word, Arc::new(RealDisk));
        let at = std::time::Instant::now();
        let got = take(&t).expect("a take");
        taking.push(us(at));
        assert_eq!(taken_rows(&got).len(), usize::try_from(chain - 1).unwrap_or(0), "every row read");
        let_go(&t, &got, 0).expect("a let-go");
        let at = std::time::Instant::now();
        let read = root::read(&RealDisk, r, TABLE).expect("a read");
        reading.push(us(at));
        assert_eq!(read.len(), taken_rows(&got).len());
    }
    (taking, reading)
}

/// A file system that does not tell two names apart gives two tables one
/// folder (DISK 2.1); here a link stands in for it. A start that holds
/// `orders` never takes the folder again for `Orders`, and makes no hold
/// there; another start that finds `orders` in its `start` is refused too.
/// Both refusals are `config` and name both tables.
fn a_folder_two_names_share_is_refused_config_naming_both() -> Result<(), String> {
    let root = Scratch::new();
    let a = takes(root.path(), 0xa, Arc::new(RealDisk));
    let ta = take(&a)?;
    std::os::unix::fs::symlink("orders", root.path().join("data").join("Orders")).map_err(|e| e.to_string())?;
    let both = |e: &::io::lease::Error| {
        let s = e.to_string();
        s.contains("config") && s.contains("orders") && s.contains("Orders")
    };
    match take_table(&a, "Orders", &|| Some(1), &|_| {}) {
        Err(e) if both(&e) => {}
        other => return Err(format!("the second name's take by the holder came to {:?}", other.map(|t| numbers(&t)))),
    }
    check!(
        names(root.path(), 0).contains(&String::from("hold-1")),
        "the holder's hold went: {:?}",
        names(root.path(), 0)
    );
    check!(!names(root.path(), 0).contains(&String::from("hold-2")), "the refused take made a hold");
    let_go(&a, &ta, 0)?;
    let b = takes(root.path(), 0xb, Arc::new(RealDisk));
    match take_table(&b, "Orders", &|| Some(1), &|_| {}) {
        Err(e) if both(&e) => {}
        other => return Err(format!("a take of the second name came to {:?}", other.map(|t| numbers(&t)))),
    }
    check!(root::read(&RealDisk, root.path(), "Orders").is_err(), "a read of the second name read the first's rows");
    Ok(())
}

/// The note of a held table's folder is by the folder's id, which the
/// system gives to a new folder once the old one is deleted: that folder is
/// no second name of the old one, and its table is taken.
fn a_folder_deleted_since_leaves_its_id_to_another_table() -> Result<(), String> {
    let root = Scratch::new();
    let a = takes(root.path(), 0xa, Arc::new(RealDisk));
    let _ta = take(&a)?;
    let of = |t: &str| root.path().join("data").join(t);
    fs::remove_dir_all(of(TABLE)).and_then(|()| fs::create_dir(of("people"))).map_err(|e| e.to_string())?;
    let id = RealDisk.file_id_of(&of("people")).map_err(|e| e.to_string())?;
    // The file system gives the id again when it likes: here it does.
    lock(&a.held).iter_mut().for_each(|(f, _)| *f = id);
    take_table(&a, "people", &|| Some(1), &|_| {}).map(|_| ()).map_err(|e| format!("another table's take: {e}"))
}

/// Names and their folders (DISK 2.1).
const NAMES: &[(&str, &str)] = &[
    ("orders", "orders"),
    ("a/b", "a%2fb"),
    ("a\\b", "a%5cb"),
    ("c:d", "c%3ad"),
    ("50%", "50%25"),
    ("%2f", "%252f"),
    (".x", "%2ex"),
    ("..", "%2e."),
    ("x.", "x."),
    ("tab\there", "tab%09here"),
    ("\u{1}", "%01"),
    ("été", "été"),
    ("日本", "日本"),
    ("#sessions", "#sessions"),
];

/// A table's folder is its name with `/`, `\`, `:`, `%`, bytes below 0x20
/// and a leading `.` escaped, letters past ASCII kept, and no two names
/// share one.
fn a_name_has_its_folder_and_two_names_never_share_one() -> Result<(), String> {
    for &(name, folder) in NAMES {
        check!(root::folder_name(name) == folder, "{name:?} has the folder {:?}", root::folder_name(name));
    }
    let all: std::collections::BTreeSet<String> = NAMES.iter().map(|(n, _)| root::folder_name(n)).collect();
    check!(all.len() == NAMES.len(), "two names share a folder");
    Ok(())
}

/// A name past 200 written bytes keeps its first 180, cut before a letter
/// or an escape, then `%~` and its hash.
fn a_long_name_keeps_its_first_180_bytes_and_its_hash() -> Result<(), String> {
    let long = "x".repeat(300);
    let f = root::folder_name(&long);
    check!(f.len() == 180 + 2 + 16 && f.starts_with(&"x".repeat(180)) && f[180..].starts_with("%~"), "{f}");
    check!(root::folder_name(&"x".repeat(301)) != f, "another long name has the same folder");
    let head = |name: &str| root::folder_name(name).split("%~").next().map(str::len);
    check!(head(&"/".repeat(100)) == Some(180), "escapes cut at {:?}", head(&"/".repeat(100)));
    check!(head(&format!("a{}", "é".repeat(150))) == Some(179), "a letter of two bytes is cut");
    let both = format!("{}/{}", "x".repeat(178), "y".repeat(30));
    check!(head(&both) == Some(178), "an escape is cut at {:?}", head(&both));
    check!(root::folder_name(&"x".repeat(200)) == "x".repeat(200), "200 written bytes are cut");
    Ok(())
}
