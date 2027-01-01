//! What a follower reads (spec/DISK.md 2.13): a holder's journal, its rows
//! made by hand, and the reader of another server start of the root, whose
//! turns the row makes. Each group's rows must come once, in order, numbered
//! from 1, and end where the restore does.
//!
//! The runner is `tests/follow.rs`; the rows run in `plants.rs` too. Two
//! whole servers follow each other in `common/hrows/follow.rs`.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use ::io::disk::Op;
use ::io::hold::Hold;
use ::io::journal::{Dials, Journal, Start};
use ::io::reader::{JournalReader, Step};
use ::io::tables::Tables;
use ::io::Refused;
use kernel::{Back, Restore, Row};
use wire::rows::Body;
use wire::start::{Saved, Table};
use wire::tape::{Ends, Group};
use wire::Reader;

use super::fault::FaultDisk;
use super::jr::{self, Machine, Opened, Rows, GA, GB, JD};
use super::jrows::{flip, offset_of, write_all};
use super::trows::save_file;
use super::{mark_table, restores, take_table, Row as TableRow, ADDRESS};
use crate::check;

pub const FOLLOWER_ROWS: &[(&str, TableRow)] = &[
    ("a_follower_gives_each_line_once_as_the_log_grows", a_follower_gives_each_line_once_as_the_log_grows),
    (
        "groups_that_begin_at_different_lines_of_a_log_get_each_once",
        groups_that_begin_at_different_lines_of_a_log_get_each_once,
    ),
    ("a_group_with_no_line_yet_takes_a_later_save", a_group_with_no_line_yet_takes_a_later_save),
    ("a_line_not_whole_is_not_there_yet", a_line_not_whole_is_not_there_yet),
    ("lines_read_under_a_hold_that_fell_are_not_given", lines_read_under_a_hold_that_fell_are_not_given),
    ("a_hold_with_no_start_yet_is_not_followed", a_hold_with_no_start_yet_is_not_followed),
    (
        "a_follower_goes_to_the_next_holder_with_no_line_to_read",
        a_follower_goes_to_the_next_holder_with_no_line_to_read,
    ),
    ("lines_whose_look_fails_are_not_given", lines_whose_look_fails_are_not_given),
    ("another_table_in_the_folder_ends_the_restore", another_table_in_the_folder_ends_the_restore),
    ("a_take_ends_the_restore_with_the_lines_not_yet_given", a_take_ends_the_restore_with_the_lines_not_yet_given),
    ("a_take_goes_on_from_its_followers_line", a_take_goes_on_from_its_followers_line),
    ("a_log_file_that_opens_no_more_breaks_its_table_alone", a_log_file_that_opens_no_more_breaks_its_table_alone),
    ("lines_that_do_not_read_are_left_to_the_take", lines_that_do_not_read_are_left_to_the_take),
    ("a_start_deleted_while_it_is_read_is_not_a_loss", a_start_deleted_while_it_is_read_is_not_a_loss),
    ("a_restore_asked_again_ends_the_one_before", a_restore_asked_again_ends_the_one_before),
    (
        "a_restore_followed_ends_before_the_next_whoever_has_the_table",
        a_restore_followed_ends_before_the_next_whoever_has_the_table,
    ),
    ("a_restore_followed_ends_as_its_table_closes", a_restore_followed_ends_as_its_table_closes),
    ("a_run_asked_under_a_hold_that_fell_waits_for_no_take", a_run_asked_under_a_hold_that_fell_waits_for_no_take),
];

/// The table, by its id's two groups.
const NAME: &str = "a";
const G0: Group = GA;
const G1: Group = Group { resource: GA.resource, group: 1 };

/// Rows of up to 40 KiB, more than a tail first reads, a few of them a
/// segment.
const WIDE: Dials =
    Dials { segment: 256 << 10, margin: 64 << 10, cap: 48 << 10, row: 48 << 10, piece: 8 << 10, save: 64 << 20 };

/// A server start that holds the table and writes rows of it.
struct Holder {
    /// Its place among the machine's processes, from 0.
    k: u32,
    /// Its place among the lives, from 1.
    life: usize,
    o: Opened,
    holds: Vec<Hold>,
    j: Journal,
    rows: Rows,
}

impl Holder {
    /// The next process of `m`, which takes the table.
    fn start(m: &mut Machine, k: u32, dials: Dials) -> Result<Holder, String> {
        Holder::start_as(m, k, dials, G0.resource)
    }

    /// The same, which founds it with the id `id` when it finds none.
    fn start_as(m: &mut Machine, k: u32, dials: Dials, id: [u8; 16]) -> Result<Holder, String> {
        let d = m.next();
        let o = m.opened(&d).map_err(|e| e.to_string())?;
        let start = Start { next: o.next, ..Start::default() };
        let j = Journal::start(o.files(), start, dials).map_err(|e| e.to_string())?;
        let feed = j.feed();
        let mut t = take_table(&o.takes, NAME, &|| feed.place(), &|_| {}).map_err(|e| format!("a take: {e}"))?;
        if t.holds[0].start.table == Table::None {
            mark_table(&o.takes, NAME, &mut t.holds, Table::Kept(id)).map_err(|e| e.to_string())?;
        }
        let rows = Rows::from(o.next);
        Ok(Holder { k, life: m.words.len(), o, holds: t.holds, j, rows })
    }

    fn writes(&self, rows: &[Row]) -> Result<(), String> {
        write_all(&self.j, rows, 3).map(|_| ())
    }

    /// Writes, for each of `more`, a group, how many entries its log has and
    /// how many come, those; another table's lines come first.
    fn goes_on(&mut self, more: &[(Group, usize, usize)]) -> Result<Vec<Row>, String> {
        let first = self.rows.entries(GB, 1, 60).remove(0);
        let new = |(g, had, n): &(Group, usize, usize)| self.rows.entries(*g, had + n, 100).split_off(*had);
        let mut own: Vec<Row> = more.iter().flat_map(new).collect();
        for (chain, row) in (first.chain + 1..).zip(&mut own) {
            row.chain = chain;
        }
        self.writes(&[first])?;
        self.writes(&own)?;
        Ok(own)
    }

    /// Saves `g`'s rows, whose log is `rows` up to here.
    fn saves(&mut self, m: &Machine, g: Group, rows: &[Row]) -> Result<(), String> {
        let hold = self.holds[usize::from(g.group)].n;
        let (index, mark) = (u64::try_from(rows.len()).unwrap(), rows[rows.len() - 1].chain);
        let file = Saved { hold, word: m.words[self.life - 1], index, term: 1 };
        let takes = &self.o.takes;
        let rows = save_file(&takes.folder(NAME, g.group), takes.member, g, file, mark);
        let named =
            takes.saved(NAME, &mut self.holds[usize::from(g.group)], &rows, (1, 1)).map_err(|e| e.to_string())?;
        check!(named, "the saved rows are not named");
        Ok(())
    }

    /// Dead to every other process, though its threads still run.
    fn dies(&self, m: &Machine) {
        m.world.kill(5000 + self.k);
    }
}

/// What a restore of a group gave.
#[derive(Default)]
struct Got {
    rows: Vec<Row>,
    end: Option<Ends>,
    /// The holders it followed, by their addresses.
    follows: Vec<String>,
    /// Whether saved rows came first.
    saved: bool,
    /// The restores before it, ended.
    ended: usize,
}

/// What the reader says to `ask`, asked until it waits for no take.
fn answered<T>(what: &str, ask: impl Fn() -> Result<Option<T>, Refused>) -> Result<T, String> {
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(said) = ask().map_err(|e| e.to_string())? {
            return Ok(said);
        }
        check!(Instant::now() < end, "{what}: no answer");
        thread::sleep(Duration::from_millis(1));
    }
}

/// A server start that follows the table, no kernel thread behind it.
struct Follower {
    d: Arc<FaultDisk>,
    o: Opened,
    j: Journal,
    tables: Arc<Tables>,
    reader: JournalReader,
    /// The time of its next turn: no time passes, so no poll comes due.
    now: u64,
    got: [Got; 2],
}

impl Follower {
    fn start(m: &mut Machine, dials: Dials) -> Result<Follower, String> {
        let d = m.next();
        let o = m.opened(&d).map_err(|e| e.to_string())?;
        let start = Start { next: o.next, ..Start::default() };
        let j = Journal::start(o.files(), start, dials).map_err(|e| e.to_string())?;
        let tables = Tables::new(o.takes.clone(), j.feed(), &[(String::from(NAME), G0.resource)]);
        let reader = JournalReader::new(Arc::clone(&tables), dials.piece);
        Ok(Follower { d, o, j, tables, reader, now: 1, got: Default::default() })
    }

    /// Both groups' restores, asked until they are answered: their first
    /// steps.
    fn restores(&self) -> Result<Vec<Vec<Step>>, String> {
        let r = |g| Restore { resource: G0.resource, last: 0, group: Some(g), anew: true };
        let (r0, r1, mark) = (r(0), r(1), self.j.durable());
        restores(&self.reader, &[(&r0, mark), (&r1, mark)]).map_err(|e| e.to_string())
    }

    /// Asks both groups' restores and takes their first steps in, which name
    /// the holder and hold no row: asks go to it before its log is read.
    fn asks(&mut self) -> Result<(), String> {
        let steps = self.restores()?;
        let first = |s: &Step| matches!(s, Step::Follows(_)) || matches!(s, Step::Boot(_, p) if p.end == Ends::Last);
        let read = !steps.iter().flatten().all(first);
        check!(!read, "the log is read before the holder is named");
        [G0, G1].into_iter().zip(steps).try_for_each(|(g, steps)| self.takes(g, steps))
    }

    /// Takes in `steps` of `g`'s restore, as Node does.
    fn takes(&mut self, g: Group, steps: Vec<Step>) -> Result<(), String> {
        let got = &mut self.got[usize::from(g.group)];
        for s in steps {
            match s {
                Step::Follows((of, address)) => {
                    check!(of == g, "{g:?} follows {of:?}");
                    got.follows.push(address);
                }
                Step::Boot(of, p) => {
                    check!(of == g, "a piece of {of:?} among {g:?}'s");
                    if got.end == Some(Ends::Last) {
                        *got =
                            Got { ended: got.ended + 1, follows: std::mem::take(&mut got.follows), ..Got::default() };
                    }
                    let next = got.rows.last().map_or(1, |r| r.chain + 1);
                    let chains = jr::chains(&p.rows);
                    let want: Vec<u64> = (p.first..=p.last).collect();
                    check!(
                        p.first == next && chains == want,
                        "{g:?}: a piece from {}, not {next}: {chains:?}",
                        p.first
                    );
                    got.rows.extend(p.rows);
                    got.end = Some(p.end);
                }
                Step::Next(_) if got.end.is_none() && !got.saved => got.saved = true,
                s => return Err(format!("{g:?}: a step of saved rows late: {s:?}")),
            }
        }
        Ok(())
    }

    /// One turn; with `poll` each hold is looked at.
    fn turn(&mut self, poll: bool) -> Result<bool, String> {
        self.now += if poll { 1 << 40 } else { 0 };
        let t = self.reader.turn(self.now, &mut |_, _| false);
        check!(t.failed.is_none(), "a turn stops the server: {:?}", t.failed);
        t.steps.into_iter().try_for_each(|(g, steps)| self.takes(g, steps))?;
        Ok(t.more)
    }

    /// Turns until each group's restore says `end` and gave `want`'s rows of
    /// it; one with no row wanted says nothing yet, until its last piece.
    fn gives(&mut self, want: &[Row], end: Ends) -> Result<(), String> {
        let want = [G0, G1].map(|g| -> Vec<Row> {
            let of = want.iter().filter(|r| r.group == g);
            (1..).zip(of).map(|(chain, r)| Row { chain, ..r.clone() }).collect()
        });
        let ends = [0, 1].map(|g| (end == Ends::Last || self.got[g].saved || !want[g].is_empty()).then_some(end));
        let until = Instant::now() + Duration::from_secs(5);
        loop {
            self.turn(false)?;
            let of = self.got.iter().zip(&want).zip(ends);
            let all = of.into_iter().all(|((got, want), end)| got.end == end && got.rows.len() >= want.len());
            if all || Instant::now() > until {
                break;
            }
            thread::sleep(Duration::from_millis(1));
        }
        for (g, (got, want)) in self.got.iter().zip(&want).enumerate() {
            let said = |rows: &[Row]| rows.iter().map(|r| r.bytes()).collect::<Vec<_>>();
            check!(got.rows == *want, "group {g} has {:?}, not {:?}", said(&got.rows), said(want));
            check!(got.end == ends[g], "group {g} ends {:?}, not {:?}", got.end, ends[g]);
        }
        Ok(())
    }
}

/// Every line of the table's, whatever its size and whichever log file it is
/// in, comes once: those there at the open, and each that is written later. A
/// line of another table's is passed over. A part of the log is read from
/// what was given (spec/LOG.md pick 5).
fn a_follower_gives_each_line_once_as_the_log_grows() -> Result<(), String> {
    let mut m = Machine::new();
    let mut h = Holder::start(&mut m, 0, WIDE)?;
    let mut all = h.rows.entries(G0, 5, 100);
    all.extend(h.rows.entries(GB, 2, 100));
    all.extend(h.rows.entries(G1, 3, 100));
    h.writes(&all)?;
    let mut f = Follower::start(&mut m, WIDE)?;
    f.asks()?;
    f.gives(&all, Ends::Now)?;
    check!(f.got[0].follows == [ADDRESS], "the holder is not named: {:?}", f.got[0].follows);
    for k in 0..12 {
        let mut more = Vec::new();
        for len in [60, 20_000, 700, 40_000] {
            more.extend(h.rows.entries(if k % 3 == 0 { G1 } else { G0 }, 1, len));
            more.extend(h.rows.entries(GB, 1, 60));
        }
        h.writes(&more)?;
        all.extend(more);
        if k % 2 == 0 {
            f.gives(&all, Ends::Now)?;
        }
    }
    f.gives(&all, Ends::Now)?;
    let segments = fs::read_dir(m.log()).map_err(|e| e.to_string())?.flatten();
    let own = format!("{:016x}-", m.words[h.life - 1]);
    let segments = segments.filter(|e| e.file_name().to_string_lossy().starts_with(&own)).count();
    check!(segments >= 4, "the log is in {segments} files");
    let entries = u64::try_from(f.got[0].rows.len()).unwrap();
    for (first, last) in [(1, 3), (entries - 1, entries)] {
        let b = Back { group: G0, voter: 0, first, last };
        let read = f.reader.back(&b, 0).map_err(|e| e.to_string())?.flatten();
        let read = read.map(|r| (r.first, r.rows.len()));
        check!(read == Some((first, usize::try_from(last - first + 1).unwrap())), "{first} to {last} reads {read:?}");
    }
    Ok(())
}

/// One group's saved rows stand past lines of the other's, so the holder's
/// log is read from one line for the first and from an earlier one for the
/// second, asked together: each line comes once, those that the saved rows
/// stand for not at all.
fn groups_that_begin_at_different_lines_of_a_log_get_each_once() -> Result<(), String> {
    let mut m = Machine::new();
    let mut h = Holder::start(&mut m, 0, JD)?;
    let mut all = h.rows.entries(G1, 2, 100);
    let first = h.rows.entries(G0, 4, 100);
    h.writes(&all)?;
    h.writes(&first)?;
    h.saves(&m, G0, &first)?;
    let more: Vec<Row> = [G0, G1, G0].into_iter().flat_map(|g| h.rows.entries(g, 1, 100)).collect();
    h.writes(&more[..1])?;
    all.push(more[0].clone());
    let mut f = Follower::start(&mut m, JD)?;
    f.asks()?;
    f.gives(&all, Ends::Now)?;
    h.writes(&more[1..])?;
    all.extend_from_slice(&more[1..]);
    f.gives(&all, Ends::Now)?;
    check!(f.got[0].saved && !f.got[1].saved, "saved rows are not where they are");
    Ok(())
}

/// A group whose holder dies before it wrote a line of it, and whose next
/// holder saves its rows: nothing was said of it, so the saved rows still go
/// before its first line.
fn a_group_with_no_line_yet_takes_a_later_save() -> Result<(), String> {
    let mut m = Machine::new();
    let mut a = Holder::start(&mut m, 0, JD)?;
    let mut all = a.rows.entries(G0, 4, 100);
    a.writes(&all)?;
    let mut f = Follower::start(&mut m, JD)?;
    f.asks()?;
    f.gives(&all, Ends::Now)?;
    // The next start takes the table, not the follower.
    let held = f.d.pause(&[Op::HardLink], "hold-*");
    a.dies(&m);
    let mut b = Holder::start(&mut m, 2, JD)?;
    let first = b.goes_on(&[(G1, 0, 4)])?;
    b.saves(&m, G1, &first)?;
    all.extend(b.goes_on(&[(G1, 0, 1), (G0, 4, 1)])?);
    f.turn(true)?;
    f.gives(&all, Ends::Now)?;
    check!(f.got[1].saved && !f.got[0].saved, "saved rows are not where they are");
    held.go();
    Ok(())
}

/// The holder writes a line while it is read: until all of it is there, the
/// follower has none of it.
fn a_line_not_whole_is_not_there_yet() -> Result<(), String> {
    let mut m = Machine::new();
    let mut h = Holder::start(&mut m, 0, JD)?;
    let rows = h.rows.entries(G0, 4, 400);
    h.writes(&rows)?;
    let file = m.seg(h.life, rows[0].chain);
    let whole = fs::read(&file).map_err(|e| e.to_string())?;
    let at = offset_of(&file, rows[3].chain).ok_or("the last line is not in the first file")?;
    for cut in [at, at + 3, at + 40, at + 300] {
        let mut torn = whole.clone();
        torn[cut..].fill(0);
        fs::write(&file, &torn).map_err(|e| e.to_string())?;
        let mut f = Follower::start(&mut m, JD)?;
        f.asks()?;
        f.gives(&rows[..3], Ends::Now)?;
        fs::write(&file, &whole).map_err(|e| e.to_string())?;
        f.gives(&rows, Ends::Now)?;
    }
    Ok(())
}

/// `dir-lease.8/follow`: a holder beaten while it hangs wakes and writes
/// lines that no later holder stands on. The follower reads them, looks, and
/// drops them; it goes on with the lines of the start that beat the holder.
fn lines_read_under_a_hold_that_fell_are_not_given() -> Result<(), String> {
    let mut m = Machine::new();
    let mut a = Holder::start(&mut m, 0, JD)?;
    let mut all = a.rows.entries(G0, 4, 100);
    all.extend(a.rows.entries(G1, 2, 100));
    a.writes(&all)?;
    let mut f = Follower::start(&mut m, JD)?;
    f.asks()?;
    f.gives(&all, Ends::Now)?;
    // The next start takes the table, not the follower, whose own take tells
    // it of no later hold.
    let held = f.d.pause(&[Op::HardLink], "hold-*");
    a.dies(&m);
    check!(held.arrived(), "the follower makes no hold");
    let mut b = Holder::start(&mut m, 2, JD)?;
    let late = a.rows.entries(G0, 2, 100);
    a.writes(&late)?;
    f.gives(&all, Ends::Now)?;
    // Entries of the same indexes as the late ones, and others.
    let own = b.goes_on(&[(G0, 4, 3), (G1, 2, 2)])?;
    all.extend(own);
    f.gives(&all, Ends::Now)?;
    held.go();
    Ok(())
}

/// The same while the beaten holder is awake again, so it looks live, and the
/// start that beat it has made its holds and not yet written its `start`s:
/// the newest `start` there is the beaten one's, and no line is read under
/// it.
fn a_hold_with_no_start_yet_is_not_followed() -> Result<(), String> {
    let mut m = Machine::new();
    let mut a = Holder::start(&mut m, 0, JD)?;
    let mut all = a.rows.entries(G0, 4, 100);
    a.writes(&all)?;
    let mut f = Follower::start(&mut m, JD)?;
    // The next start takes the table, not the follower.
    let held = f.d.pause(&[Op::HardLink], "hold-*");
    f.asks()?;
    f.gives(&all, Ends::Now)?;
    a.dies(&m);
    let d = m.next();
    let o = m.opened(&d).map_err(|e| e.to_string())?;
    let start = d.pause(&[Op::Rename], "start-2-*.new");
    thread::scope(|s| {
        let b = s.spawn(|| take_table(&o.takes, NAME, &|| o.own_from(), &|_| {}).map(|_| ()));
        check!(start.arrived(), "the second start writes no start file");
        m.world.run(5000, 6000);
        let late = a.rows.entries(G0, 2, 100);
        a.writes(&late)?;
        let turns = (0..4).try_for_each(|_| f.turn(true).map(|_| ()));
        start.go();
        b.join().map_err(|_| "a take panicked")?.map_err(|e| format!("a take: {e}"))?;
        turns?;
        f.gives(&all, Ends::Now)
    })?;
    all.truncate(4);
    f.turn(true)?;
    f.gives(&all, Ends::Now)?;
    held.go();
    Ok(())
}

/// A holder dies and another start takes the table, which writes nothing yet:
/// as soon as this one's take finds that, the follower goes on under the new
/// holder, with no line to read and no poll due, so asks go there.
fn a_follower_goes_to_the_next_holder_with_no_line_to_read() -> Result<(), String> {
    let mut m = Machine::new();
    let mut a = Holder::start(&mut m, 0, JD)?;
    let mut all = a.rows.entries(G0, 4, 100);
    all.extend(a.rows.entries(G1, 2, 100));
    a.writes(&all)?;
    let mut f = Follower::start(&mut m, JD)?;
    f.asks()?;
    f.gives(&all, Ends::Now)?;
    // The next start takes the table, not the follower.
    let held = f.d.pause(&[Op::HardLink], "hold-*");
    a.dies(&m);
    let b = Holder::start(&mut m, 2, JD)?;
    held.go();
    let end = Instant::now() + Duration::from_secs(5);
    while f.got.iter().any(|got| got.follows.len() < 2) {
        check!(Instant::now() < end, "it follows {:?}", f.got.each_ref().map(|got| &got.follows));
        f.turn(false)?;
        thread::sleep(Duration::from_millis(1));
    }
    drop(b);
    f.gives(&all, Ends::Now)
}

/// A look that the disk fails is no look: what was read before it is not
/// given.
fn lines_whose_look_fails_are_not_given() -> Result<(), String> {
    let mut m = Machine::new();
    let mut h = Holder::start(&mut m, 0, JD)?;
    let all = h.rows.entries(G0, 4, 100);
    h.writes(&all)?;
    let mut f = Follower::start(&mut m, JD)?;
    f.asks()?;
    f.gives(&all, Ends::Now)?;
    let more = h.rows.entries(G0, 2, 100);
    h.writes(&more)?;
    f.d.crash_at(Op::FileIdOf, "hold-*");
    for _ in 0..3 {
        let t = f.reader.turn(f.now, &mut |_, _| false);
        t.steps.into_iter().try_for_each(|(g, steps)| f.takes(g, steps))?;
    }
    check!(f.d.down(), "no look");
    check!(f.got[0].rows.len() == 4, "{} rows given", f.got[0].rows.len());
    Ok(())
}

/// The table's folder is deleted under its holder and made again by another
/// start, for a table of another id: the follower's restore ends with the
/// table lost, whoever holds it, also when no line of it was there yet and
/// none of the new one's would be given to it.
fn another_table_in_the_folder_ends_the_restore() -> Result<(), String> {
    for (taken, lines) in [(false, 4), (false, 0), (true, 4), (true, 0)] {
        let mut m = Machine::new();
        let mut a = Holder::start(&mut m, 0, JD)?;
        let all = a.rows.entries(G0, lines, 100);
        if lines > 0 {
            a.writes(&all)?;
        }
        let mut f = Follower::start(&mut m, JD)?;
        let held = f.d.pause(&[Op::HardLink], "hold-*");
        f.asks()?;
        f.gives(&all, Ends::Now)?;
        // Its take looks at the folder before the delete and after the other
        // table is there: one that it finds gone is refused (DISK 2.3).
        let looks = f.d.pause(&[Op::OpenRead], "0");
        check!(looks.arrived(), "its take looks no more");
        fs::remove_dir_all(a.o.takes.table(NAME)).map_err(|e| e.to_string())?;
        fs::remove_file(m.path(&format!("data/#held/{NAME}"))).map_err(|e| e.to_string())?;
        a.dies(&m);
        let mut b = Holder::start_as(&mut m, 2, JD, GB.resource)?;
        let own = b.rows.entries(Group { group: 0, ..GB }, 6, 100);
        b.writes(&own)?;
        looks.go();
        if taken {
            b.dies(&m);
            held.go();
            answered("the follower's take", || Ok(f.tables.held(NAME, 0).map(|_| ())))
                .map_err(|e| format!("{e}: {:?}", f.tables.why(NAME)))?;
        }
        f.turn(true)?;
        f.gives(&all, Ends::Last)?;
        let told = f.reader.tells();
        check!(told.iter().any(|t| t.0.resource == G0.resource), "taken {taken}, {lines} lines: not said to be lost");
    }
    Ok(())
}

/// The holder writes, dies, and the follower's own take holds the table: the
/// lines not yet given end the restore, and a later restore, of the table
/// closed and opened again, has them all from the first, and those this
/// start wrote since.
fn a_take_ends_the_restore_with_the_lines_not_yet_given() -> Result<(), String> {
    for late in [0, 5] {
        let mut m = Machine::new();
        let mut h = Holder::start(&mut m, 0, JD)?;
        let mut all = h.rows.entries(G0, 4, 100);
        all.extend(h.rows.entries(G1, 2, 100));
        h.writes(&all)?;
        let mut f = Follower::start(&mut m, JD)?;
        f.asks()?;
        f.gives(&all, Ends::Now)?;
        if late > 0 {
            let more = h.rows.entries(G1, late, 100);
            h.writes(&more)?;
            all.extend(more);
        }
        h.dies(&m);
        f.gives(&all, Ends::Last)?;
        h.rows.next = f.o.next;
        let own = h.rows.entries(G0, 3, 100);
        write_all(&f.j, &own, 3)?;
        all.extend(own);
        f.asks()?;
        f.gives(&all, Ends::Last)?;
        check!(f.got[0].ended == 1, "{} restores ended before the last", f.got[0].ended);
    }
    Ok(())
}

/// A take reads none of the lines its start's follower read before it, which
/// are damaged here since, so a take that reads them is refused. Its `start`
/// says the term, the vote and the commit of those lines, a cut after it the
/// last offset they leave, and each of their files is flushed before that
/// `start` is written.
fn a_take_goes_on_from_its_followers_line() -> Result<(), String> {
    let mut m = Machine::new();
    let mut h = Holder::start(&mut m, 0, JD)?;
    let mut all = h.rows.entries(G0, 40, 3_000);
    all.push(h.rows.hard(G0, 38));
    all.extend(h.rows.entries(G1, 2, 100));
    all.push(h.rows.hard(G1, 1));
    h.writes(&all)?;
    let mut f = Follower::start(&mut m, JD)?;
    f.asks()?;
    f.gives(&all, Ends::Now)?;
    let more = h.rows.entries(G1, 2, 100);
    h.writes(&more)?;
    let first = m.seg(h.life, all[0].chain);
    for row in [2, 7] {
        flip(&first, offset_of(&first, all[row].chain).ok_or("a line is not in the first file")? + 200);
    }
    let before = f.d.log().len();
    h.dies(&m);
    f.gives(&[all, more].concat(), Ends::Last)?;
    for (g, commit) in [(0, 38), (1, 1)] {
        let held = f.tables.held(NAME, g).ok_or("the group is not held")?;
        let start = held.hold().start.clone();
        check!((start.term, start.vote, start.commit) == (2, 10, commit), "group {g} starts as {start:?}");
    }
    let calls = f.d.log().split_off(before);
    let start = calls.iter().position(|c| c.op == Op::Rename && c.path.to_string_lossy().contains("/start-"));
    let flushed = |file: &Path| calls[..start.unwrap_or(0)].iter().any(|c| c.op == Op::SyncData && c.path == file);
    let own = format!("{:016x}-", m.words[h.life - 1]);
    let log = |p: &PathBuf| {
        let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
        name.strip_prefix(&own).is_some_and(|first| first.parse::<u64>().is_ok())
    };
    let files = fs::read_dir(m.log()).map_err(|e| e.to_string())?.flatten().map(|e| e.path());
    let files: Vec<_> = files.filter(log).collect();
    let missed: Vec<_> = files.iter().filter(|p| !flushed(p)).collect();
    check!(files.len() > 2 && missed.is_empty(), "of {} files these are not flushed: {missed:?}", files.len());
    h.rows.next = f.o.next;
    let cut = h.rows.cut(G1, 3);
    write_all(&f.j, core::slice::from_ref(&cut), 1)?;
    let file = m.seg(h.life + 1, cut.chain);
    let at = offset_of(&file, cut.chain).ok_or("the cut is not in the log")?;
    let bytes = fs::read(&file).map_err(|e| e.to_string())?;
    let row = Reader::new(&bytes[at..]).log_row().map_err(|e| format!("{e:?}"))?;
    check!(matches!(row.any_body(), Some(Body::Cut { offset: 6, index: 2 })), "the cut keeps {:?}", row.any_body());
    Ok(())
}

/// A log file that the follower read does not open as its take flushes it: the
/// table is broken, as where a take reads it, and the server goes on.
fn a_log_file_that_opens_no_more_breaks_its_table_alone() -> Result<(), String> {
    let mut m = Machine::new();
    let mut h = Holder::start(&mut m, 0, JD)?;
    let rows = h.rows.entries(G0, 40, 3_000);
    h.writes(&rows)?;
    let mut f = Follower::start(&mut m, JD)?;
    f.asks()?;
    f.gives(&rows, Ends::Now)?;
    let first = m.seg(h.life, rows[0].chain);
    fs::remove_file(&first).map_err(|e| e.to_string())?;
    std::os::unix::fs::symlink(&first, &first).map_err(|e| e.to_string())?;
    h.dies(&m);
    let end = Instant::now() + Duration::from_secs(5);
    let why = loop {
        f.turn(false)?;
        match f.tables.why(NAME) {
            Some(why) if !why.starts_with("followed") && !why.starts_with("held") => break why,
            why => check!(Instant::now() < end, "its take is not done: {why:?}"),
        }
        thread::sleep(Duration::from_millis(1));
    };
    check!(why.starts_with("broken\njournal-unreadable\n"), "{why}");
    Ok(())
}

/// A line damaged with a later file after it: the follower ends the restore
/// and says the table is lost, its holder named, and follows it no more. What
/// the damage comes to is the take's to say.
fn lines_that_do_not_read_are_left_to_the_take() -> Result<(), String> {
    let mut m = Machine::new();
    let mut h = Holder::start(&mut m, 0, JD)?;
    let rows = h.rows.entries(G0, 60, 3_000);
    h.writes(&rows)?;
    let first = m.seg(h.life, rows[0].chain);
    let at = offset_of(&first, rows[7].chain).ok_or("the eighth line is not in the first file")?;
    flip(&first, at + 200);
    let mut f = Follower::start(&mut m, JD)?;
    f.asks()?;
    f.gives(&rows[..7], Ends::Last)?;
    // The groups share the lines of one log.
    let both = [G0, G1].map(|of| (of, String::from(ADDRESS)));
    check!(f.reader.tells() == both, "the table is not said to be lost");
    let why = f.tables.why(NAME).unwrap_or_default();
    check!(why.starts_with("held\n"), "its open is not said to wait: {why:?}");
    let r = Restore { resource: G0.resource, last: 0, group: Some(0), anew: true };
    let steps = f.reader.restore(&r, 0).map_err(|e| e.to_string())?;
    check!(steps.as_ref().is_some_and(Vec::is_empty), "a table that is not followed gives {steps:?}");
    check!(f.reader.tells() == both[..1], "its waiting is not said");
    // Its take goes on judging the holder, which looks as it did.
    thread::sleep(Duration::from_nanos(4 * f.o.takes.dials.poll_ns));
    let steps = f.reader.restore(&r, 0).map_err(|e| e.to_string())?;
    check!(steps.as_ref().is_some_and(Vec::is_empty), "its take has it followed again: {steps:?}");
    Ok(())
}

/// The follower has listed the table's folder and is about to read its newest
/// `start` when the holder dies and another start takes the table, which
/// deletes that file: the follower goes on under the new holder.
fn a_start_deleted_while_it_is_read_is_not_a_loss() -> Result<(), String> {
    let mut m = Machine::new();
    let mut a = Holder::start(&mut m, 0, JD)?;
    let mut all = a.rows.entries(G0, 4, 100);
    a.writes(&all)?;
    let mut f = Follower::start(&mut m, JD)?;
    f.asks()?;
    f.gives(&all, Ends::Now)?;
    // The next starts take the table, not the follower.
    let takes = f.d.pause(&[Op::HardLink], "hold-*");
    a.dies(&m);
    check!(takes.arrived(), "the follower makes no hold");
    let b = Holder::start(&mut m, 2, JD)?;
    let reads = f.d.pause(&[Op::OpenRead], "start-2-*");
    let mut c = thread::scope(|s| {
        let turns = s.spawn(|| [true, false].into_iter().try_for_each(|poll| f.turn(poll).map(|_| ())));
        check!(reads.arrived(), "the follower does not read the second start");
        b.dies(&m);
        let c = Holder::start(&mut m, 3, JD);
        reads.go();
        turns.join().map_err(|_| "a turn panicked")??;
        c
    })?;
    all.extend(c.goes_on(&[(G0, 4, 3)])?);
    f.gives(&all, Ends::Now)?;
    takes.go();
    Ok(())
}

/// The app closes the table and opens it again while it is followed: the
/// restore before ends, and the new one has every line from the first.
fn a_restore_asked_again_ends_the_one_before() -> Result<(), String> {
    let mut m = Machine::new();
    let mut h = Holder::start(&mut m, 0, JD)?;
    let mut all = h.rows.entries(G0, 4, 100);
    all.extend(h.rows.entries(G1, 1, 100));
    h.writes(&all)?;
    let mut f = Follower::start(&mut m, JD)?;
    f.asks()?;
    f.gives(&all, Ends::Now)?;
    f.asks()?;
    f.gives(&all, Ends::Now)?;
    check!(f.got.iter().all(|g| g.ended == 1), "the first restores did not end");
    let more = h.rows.entries(G0, 3, 100);
    h.writes(&more)?;
    all.extend(more);
    f.gives(&all, Ends::Now)
}

/// The same where the table is this start's own by then: its holder stopped as
/// the app opened it again.
fn a_restore_followed_ends_before_the_next_whoever_has_the_table() -> Result<(), String> {
    let mut m = Machine::new();
    let mut h = Holder::start(&mut m, 0, JD)?;
    let all = [h.rows.entries(G0, 4, 100), h.rows.entries(G1, 1, 100)].concat();
    h.writes(&all)?;
    let mut f = Follower::start(&mut m, JD)?;
    f.asks()?;
    f.gives(&all, Ends::Now)?;
    h.dies(&m);
    answered("the follower's take", || Ok(f.tables.held(NAME, 0).zip(f.tables.held(NAME, 1)).map(|_| ())))?;
    for (g, steps) in [G0, G1].into_iter().zip(f.restores()?) {
        f.takes(g, steps)?;
    }
    check!(f.got.iter().all(|g| g.ended == 1), "the first restores did not end");
    f.gives(&all, Ends::Last)
}

/// A table closes here while it is followed: each restore has its last piece,
/// since Node gives no later one of the group a piece before.
fn a_restore_followed_ends_as_its_table_closes() -> Result<(), String> {
    let mut m = Machine::new();
    let mut h = Holder::start(&mut m, 0, JD)?;
    let all = [h.rows.entries(G0, 4, 100), h.rows.entries(G1, 1, 100)].concat();
    h.writes(&all)?;
    let mut f = Follower::start(&mut m, JD)?;
    f.asks()?;
    f.gives(&all, Ends::Now)?;
    f.tables.leave(NAME, None, 1, 0);
    f.gives(&all, Ends::Last)?;
    check!(f.reader.tells().is_empty(), "a table closed here is said to be lost");
    Ok(())
}

/// A start that loads a table's saved rows is beaten while it hangs, and
/// waits for the one that holds the table now: the next run it asked under
/// its old hold is answered, as a copy's that is gone, so what it asks after
/// it is not held up.
fn a_run_asked_under_a_hold_that_fell_waits_for_no_take() -> Result<(), String> {
    let mut m = Machine::new();
    let mut a = Holder::start(&mut m, 0, JD)?;
    let rows = a.rows.entries(G0, 4, 100);
    a.writes(&rows)?;
    a.saves(&m, G0, &rows)?;
    a.dies(&m);
    let f = Follower::start(&mut m, JD)?;
    let Some(Step::Next(at)) = f.restores()?.remove(0).into_iter().next() else {
        return Err("no saved rows to load".into());
    };
    check!(answered("a run", || f.reader.run(&at))?.is_some(), "no run under its hold");
    m.world.kill(5001);
    let _c = Holder::start(&mut m, 2, JD)?;
    f.tables.look();
    answered("the loss", || Ok(f.tables.held(NAME, 0).is_none().then_some(())))?;
    f.tables.retake(NAME, 0).map_err(|e| e.to_string())?;
    let run = answered("a run under the hold that fell", || f.reader.run(&at))?;
    check!(run.is_none(), "a run of a hold that fell is read");
    Ok(())
}
