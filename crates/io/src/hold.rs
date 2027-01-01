//! Taking a table (spec/DISK.md 2.3, 2.10), and a root read with no
//! server (2.11): `dir-lease.2`, `.13`, `.16`, `.17`, and `.18`'s order of
//! the deletes.
//!
//! Each group is taken by itself (2.14), and the free ones of a table in
//! one pass, group 0 first. A table whose id group 0's newest `start` does
//! not keep yet is taken whole, by who takes group 0: nobody else knows the
//! id. So is every table under the test setting `one`. For each group, in
//! its folder `data/<table>/<g>/`, the table's name written as
//! [`folder_name`] writes it:
//!
//! 1. **Take.** Judge the highest hold: none, let go, its maker's line
//!    torn, or its server start gone, and the group is free; one a live
//!    start holds waits, its address told, and is judged again. Then make
//!    `hold-<n+1>` with this start's word, whole or not at all
//!    ([`make_file`]), flush the folder, and list it again: a hold above it
//!    means this take is beaten (`.13`). The folders are made and flushed
//!    before ([`Takes::make`]), and the group's is opened once: from the
//!    first list to the deletes of step 5 each file is named under the open
//!    folder ([`at`]). A take beaten at any step, or refused, lets go every
//!    hold it made.
//! 2. **Read.** The newest `start` below the hold, the saved rows it names
//!    (2.7), by their head alone, the ranges it names and the lines of its
//!    holder from where they begin to its let-go line or to where its chain
//!    stops (`.17`), each past the saved rows' mark and read once for every
//!    group taken.
//! 3. **Flush what was read**: each log file read, by its read-only handle.
//! 4. **Write `start-<n+1>-<word>`** whole (`.16`), naming every range
//!    read, and where this start's own lines will begin.
//! 5. Look (hold-<n+2> absent, then hold-<n+1> still this take's file),
//!    then delete the old holds and old `start` files, lowest first and
//!    never the highest (`dir-lease.18`).
//!
//! A file a `start` names that is not there, or no `start` where the root
//! notes a copy: a look at the hold and a read of the newest `start` again;
//! if the take still holds and the file is still missing, the table is
//! broken.
//!
//! A table this root holds a copy of is named in `data/#held/` too, and a
//! take that finds it there and its folder not whole refuses it: a copy
//! begun anew would be a voter that forgot (`disk-incarnation.2`).
//!
//! A file system that does not tell two names apart gives two tables one
//! folder (2.1): a take of a folder this start holds for another table, or
//! whose `start` names another table, is refused `config`, naming both.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use kernel::Row;
use rule::rule;
use wire::file::Header;
use wire::start::{self, put_start, read_start, Range, Start, Table};

use crate::clock;
use crate::disk::{found, shown, Disk, FileId, Handle};
use crate::lease::{judge_start, live_now, Dials, Error, Holder, Judged, Me, Record};
use crate::look::Eye;
use crate::naps::{Naps, Pace};
use crate::parts::{by_file, File};
use crate::ranges::{after, ranges_of, unread_log, Lack, Reads};
use crate::read::{head_of, Head, Refusal};
use crate::root::{folder_name, make_dir, make_file, own, side_word, word_name, word_of, DATA, HELD, LOG};
use crate::saves::{SavedRows, FOLDER};
use crate::seen::Seen;
use crate::Refused;

/// A hold line's head (DISK 3).
const HEAD: &str = "fero-hold 1";

/// A hold file's line: `fero-hold 1 word=<16 hex> made=<ns>`.
#[must_use]
pub fn hold_line(word: u64, made: u64) -> String {
    format!("{HEAD} word={} made={made}\n", word_name(word))
}

/// What a hold file says: its maker's word, and once let go, when, and where
/// its lines stop. `None` when its first line does not read whole.
fn read_hold(bytes: &[u8]) -> Option<(u64, Option<(u64, u64)>)> {
    let text = core::str::from_utf8(bytes).ok()?;
    let mut lines = text.split_inclusive('\n');
    let first = lines.next()?.strip_suffix('\n')?.strip_prefix(HEAD)?.strip_prefix(" word=")?;
    let (word, made) = first.split_once(" made=")?;
    let word = word_of(word).filter(|_| word.len() == 16 && made.parse::<u64>().is_ok())?;
    // A second line torn, or with no `upto`, is no let-go (DISK 3).
    let left = lines.next().and_then(|l| l.strip_suffix('\n')?.strip_prefix("let-go ")?.split_once(" upto="));
    Some((word, left.and_then(|(ns, upto)| Some((ns.parse().ok()?, upto.parse().ok()?)))))
}

/// The numbers of the holds among `names`, lowest first.
fn holds(names: &[String]) -> Vec<u64> {
    let mut out: Vec<u64> = names.iter().filter_map(|n| n.strip_prefix("hold-")?.parse().ok()).collect();
    out.sort_unstable();
    out
}

/// The `start` files among `names`: each one's number and word, lowest
/// first. A side name is none.
fn starts(names: &[String]) -> Vec<(u64, u64)> {
    let mut out: Vec<(u64, u64)> = names
        .iter()
        .filter_map(|n| {
            let (m, w) = n.strip_prefix("start-")?.split_once('-')?;
            Some((m.parse().ok()?, word_of(w).filter(|_| w.len() == 16)?))
        })
        .collect();
    out.sort_unstable();
    out
}

fn start_name(m: u64, word: u64) -> String {
    format!("start-{m}-{}", word_name(word))
}

/// A hold just made: its number, the folder it is in, kept open while the
/// take goes on, its open file, the bytes of its line, where a let-go line
/// goes, and the look at it.
#[derive(Debug)]
struct Made {
    group: u16,
    n: u64,
    folder: Handle,
    handle: Handle,
    end: u64,
    eye: Eye,
}

/// What came of step 1 for a group.
enum Tried {
    Made,
    /// A hold came above it or above one made before it, or the folder went.
    Beaten,
    /// A live start holds it; whether this one follows it.
    Waits(bool),
}

/// What a take read: the table's id as group 0's newest `start` marks it,
/// and each group.
type Groups = (Table, Vec<Stood>);

/// Those, or the group that could not be read, where one is at fault, and why.
type GroupsRead = Result<Groups, (Option<u16>, Lack)>;

/// Of one group: its newest `start`, the ranges to name again, and its log.
type Stood = (Option<Start>, Vec<Range>, Log);

/// What the newest `start` of group `g` names: its saved rows, the ranges of
/// its lines, those of them past the saved rows, and what is read: the lines
/// past what is known of the group, none for a table with no id yet.
struct Named {
    g: u16,
    start: Option<Start>,
    saved: Option<SavedRows>,
    lines: Vec<Range>,
    past: Vec<Range>,
    rest: Vec<Range>,
    seen: Option<Seen>,
}

/// Where a group's rows are read from.
#[derive(Debug, Default)]
pub struct Log {
    /// The rows of the lines a take read, until a restore takes them: those
    /// past the saved rows' mark. None of a take that went on from its
    /// follower's line.
    pub rows: Option<Vec<Row>>,
    /// The files its lines are in, in the order read: those of the ranges
    /// its `start` names, then this start's own ([`Takes::files`]).
    pub files: Vec<File>,
    /// Its newest saved rows.
    pub saved: Option<Arc<SavedRows>>,
    /// What is known of the group at the last line its take read or stood on.
    pub(crate) seen: Option<Seen>,
}

impl Log {
    /// The lines read after the saved rows, or, for a group whose rows are
    /// here (`whole`), all: those of each file, the first one's from past
    /// the mark.
    pub(crate) fn past(&self, whole: bool) -> Vec<Range> {
        let lines: Vec<Range> = self.files.iter().map(|f| f.lines).collect();
        let saved = self.saved.as_deref().filter(|_| !whole);
        saved.and_then(|s| after(&lines, s.place())).unwrap_or(lines)
    }
}

/// A group this start holds: its hold's number, its open file, where a
/// let-go line goes, the look at it, and the `start` it wrote.
#[derive(Debug)]
pub struct Hold {
    /// The group.
    pub group: u16,
    /// The hold's number.
    pub n: u64,
    handle: Handle,
    end: u64,
    /// The look at it (DISK 2.5).
    pub eye: Eye,
    /// The `start`, as written.
    pub start: Start,
}

/// The groups of a table taken, group 0's first, and each one's log.
#[derive(Debug)]
pub struct Taken {
    /// The holds.
    pub holds: Vec<Hold>,
    /// The logs.
    pub logs: Vec<Log>,
}

/// What a take waits for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Waits {
    /// The number of the live holder's hold; 0 where none was met.
    pub hold: u64,
    /// The live holder's address; empty when it waits for room on the disk.
    pub address: String,
    /// The table's id, when this start can follow the holder (DISK 2.13):
    /// it runs in this boot, and keeps the id.
    pub follows: Option<[u8; 16]>,
}

/// What a take asks of who runs it, and what it tells it.
#[derive(Clone, Copy)]
#[expect(missing_debug_implementations, reason = "its closures have none")]
pub struct Says<'a> {
    /// Where this start's own lines will begin, asked once the groups are
    /// held ([`crate::journal::Feed::place`]).
    pub own_from: &'a dyn Fn() -> Option<u64>,
    /// What a group waits for; `None` once it is taken.
    pub waiting: &'a dyn Fn(u16, Option<Waits>),
    /// Whether the share names this start for a group that is free (DISK
    /// 2.14).
    pub mine: &'a dyn Fn(u16) -> bool,
    /// What this start's follower knows of a group (DISK 2.13).
    pub seen: &'a dyn Fn(u16) -> Option<Seen>,
}

/// A live start that holds a group, as a follower reads it (DISK 2.13).
#[derive(Debug)]
pub(crate) struct Standing {
    pub(crate) address: String,
    /// The look at its hold.
    pub(crate) eye: Eye,
    /// The `start` it wrote.
    pub(crate) start: Start,
}

/// One server start's takes, on one root.
#[derive(Clone, Debug)]
pub struct Takes {
    /// The disk.
    pub disk: Arc<dyn Disk>,
    /// The root.
    pub root: PathBuf,
    /// The store's folder, where a table dropped is marked (`gone.rs`); none
    /// for a root alone (DISK 2.9).
    pub objects: Option<PathBuf>,
    /// This start's word.
    pub word: u64,
    /// The root's id.
    pub member: [u8; 16],
    /// This process, for judging others.
    pub me: Me,
    /// The lease's dials, by which a start is judged.
    pub dials: Dials,
    /// Whether it takes each group by itself, and follows one a live start
    /// holds (DISK 2.13, 2.14): not under the test setting `one`.
    pub apart: bool,
    /// The tables this start holds, by their folder's id: a folder is
    /// never taken for two (DISK 2.1).
    pub held: Arc<Mutex<Vec<(FileId, String)>>>,
    /// The tables this start noted in `#held/`, or found there, and their
    /// ids.
    pub noted: Arc<Mutex<BTreeMap<String, [u8; 16]>>>,
    /// What its takes that wait are woken by.
    pub naps: Arc<Naps>,
}

/// The path under which the open folder `folder` names its files
/// (`dir-lease.13`). Off, its own path, which names whatever folder is
/// there now.
pub(crate) fn at(folder: &Handle) -> PathBuf {
    rule!("dir-lease.13/folder", folder.inside(), off = folder.path().to_path_buf())
}

/// The id a `start`'s mark keeps, if it does.
const fn kept(t: Table) -> Option<[u8; 16]> {
    match t {
        Table::Kept(id) => Some(id),
        _ => None,
    }
}

/// The id a `start`'s mark names, if any.
#[must_use]
pub const fn id_of(t: Table) -> Option<[u8; 16]> {
    match t {
        Table::None => None,
        Table::Candidate(id) | Table::Kept(id) => Some(id),
    }
}

impl Takes {
    pub(crate) fn log(&self) -> PathBuf {
        self.root.join(DATA).join(LOG)
    }

    /// Whether server start `w` was condemned: a write or a flush failed
    /// in it (`journal.12`).
    fn is_condemned(&self, w: u64) -> io::Result<bool> {
        Ok(found(self.disk.file_id_of(&self.log().join(format!("{}-condemned", word_name(w)))))?.is_some())
    }

    /// `journal.12` in a take whose own flush failed: this start's
    /// `<word>-condemned` made and flushed, so a later take of a table it
    /// held or was taking refuses too; the disk's error, which stops the
    /// server.
    fn condemn(&self, why: &str) -> Error {
        let log = self.log();
        // One there already says the same.
        if let Ok(h) = self.disk.create_new(&log.join(format!("{}-condemned", word_name(self.word)))) {
            let _ = self.disk.sync_all(&h).and_then(|()| self.disk.sync_dir(&log));
        }
        io::Error::other(format!("{why}; the dir {} is condemned", self.root.display())).into()
    }

    /// Refuses a table that stands on start `w`, once that one is marked
    /// condemned: the mark is its own, so this start makes none (DISK 2.3).
    pub(crate) fn sound(&self, w: u64) -> Result<(), Error> {
        if w == self.word || !self.is_condemned(w)? {
            return Ok(());
        }
        let why = format!("a flush failed in the server start {}, whose log the table stands on", word_name(w));
        Err(Refused::dir_condemned(format!("{why}, in the dir {}", self.root.display())).into())
    }

    /// `table`'s folder.
    #[must_use]
    pub fn table(&self, table: &str) -> PathBuf {
        self.root.join(DATA).join(folder_name(table))
    }

    /// Group `g`'s folder of `table`.
    #[must_use]
    pub fn folder(&self, table: &str, g: u16) -> PathBuf {
        self.table(table).join(g.to_string())
    }

    /// Notes that this start holds `table`, by its folder's id, or refuses
    /// it `config` when another table it holds has that folder (DISK 2.1).
    /// False when the folder went.
    fn claim(&self, table: &str) -> Result<bool, Error> {
        // `.` names the folder itself, whatever name led to it.
        let id = |t: &str| found(self.disk.file_id_of(&self.table(t).join(".")));
        let Some(own) = id(table)? else { return Ok(false) };
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, other)) = held.iter().find(|(f, t)| *f == own && t != table) {
            // A folder deleted since leaves its id to a new one.
            if id(other)? == Some(own) {
                return Err(alias(&self.table(table), other, table));
            }
        }
        held.retain(|(f, t)| *f != own && t != table);
        held.push((own, String::from(table)));
        Ok(true)
    }

    /// Takes those of `groups` of `table` that are free (the module's page),
    /// one call a try: `None` when none was, after a wait at `pace`, which is
    /// kept from call to call, or when the take was beaten.
    ///
    /// # Errors
    /// A refusal breaks these groups alone (DISK 2.3): `journal-unreadable`
    /// for a file its `start` names gone, or a hold, a `start`, a log or the
    /// record of a start that does not read; `group-tainted`, `dir-version`
    /// or `dir-condemned` for a log file read as boot judges it; `config`
    /// for two names in one folder. The disk's error stops the server.
    pub fn take(&self, table: &str, groups: &[u16], pace: &mut Pace, says: Says<'_>) -> Result<Option<Taken>, Error> {
        if own(table) {
            let why = format!("no table is named {table}: data/{table} is fero's own (DISK 2.1)");
            return Err(Refused::config(why).into());
        }
        // Again once beaten: a table's folder may be deleted under a wait,
        // which the try after it finds, or under these.
        if !std::mem::take(&mut pace.waited) && !(self.make(table)? && self.claim(table)?) {
            self.naps.nap(pace, self.dials.poll_ns);
            return Ok(None);
        }
        // `dir-lease.2`: every group held before anything of it is read.
        // Off, the groups are read first and held after, so the lines a
        // holder writes while the take waits count for nothing.
        let early = rule!(
            "dir-lease.2",
            None,
            off = {
                let all: Vec<_> = groups.iter().map(|&g| (g, self.folder(table, g), u64::MAX)).collect();
                Some(self.read_groups(table, &all, says))
            }
        );
        let (mut made, mut place) = (Vec::new(), 1);
        let tried = self.hold_free(table, groups, &mut made, pace, says);
        let stood = match tried {
            Ok(Tried::Made) => {
                (says.own_from)().ok_or_else(|| io::Error::other("the journal stopped").into()).and_then(|p| {
                    place = p;
                    self.stand(table, &made, (place, early), says)
                })
            }
            _ => Ok(None),
        };
        if let Ok(Some(stood)) = stood {
            let hold = |(m, (start, log)): (Made, _)| {
                (Hold { group: m.group, n: m.n, handle: m.handle, end: m.end, eye: m.eye, start }, log)
            };
            let (holds, logs) = made.into_iter().zip(stood).map(hold).unzip();
            return Ok(Some(Taken { holds, logs }));
        }
        // Beaten or refused, it keeps no hold another take would wait for; it
        // wrote no line of the table from `place` on.
        self.end(made.iter().map(|m| (&m.handle, m.end)), place - 1)?;
        stood?;
        if let Tried::Waits(followed) = tried? {
            self.naps.wait(pace, followed, self.dials.poll_ns);
        }
        Ok(None)
    }

    /// Step 1 for each of `groups` that is free, each hold made put in
    /// `made`: made, beaten, or, with none free, whether each is followed.
    fn hold_free(
        &self,
        table: &str,
        groups: &[u16],
        made: &mut Vec<Made>,
        pace: &mut Pace,
        says: Says<'_>,
    ) -> Result<Tried, Error> {
        // Whether the table is taken whole (DISK 2.14): then group 1's holder
        // waits for nobody.
        let (mut whole, mut followed) = (!self.apart, true);
        for g in 0..2 {
            let (asked, home) = (groups.contains(&g), !made.is_empty());
            if g > 0 && !whole && (asked || home) {
                whole = self.kept(table).map_err(|e| e.of(Some(g)))?.is_none();
            }
            // With group 0 of a table taken whole comes its other, whoever
            // asked for it: one left out has no `start` once the id is kept,
            // which reads as a folder deleted.
            if !asked && !(whole && home) {
                continue;
            }
            if whole && g > 0 && made.is_empty() {
                // Who holds group 0 takes this one.
                let w = self.holder(table, 0).map(|h| Waits { address: h.address, ..Waits::default() });
                (says.waiting)(g, Some(w.unwrap_or_default()));
                followed = false;
                continue;
            }
            match self.hold(table, g, whole, made, pace, says).map_err(|e| e.of(Some(g)))? {
                Tried::Made => {
                    pace.held(g);
                    (says.waiting)(g, None);
                }
                Tried::Beaten => return Ok(Tried::Beaten),
                Tried::Waits(f) => followed &= f,
            }
        }
        Ok(if made.is_empty() { Tried::Waits(followed) } else { Tried::Made })
    }

    /// The id of `table`, once group 0's newest `start` keeps it.
    pub(crate) fn kept(&self, table: &str) -> Result<Option<[u8; 16]>, Error> {
        let mut missed = None;
        loop {
            match self.newest(table, &self.folder(table, 0), u64::MAX) {
                Ok(start) => return Ok(start.and_then(|s| kept(s.table))),
                Err(Lack::Stop(e)) => return Err(e),
                // Deleted since the list, by the take of a newer hold.
                Err(Lack::Missing(file)) if missed.as_ref() == Some(&file) => return Err(missing(table, &file)),
                Err(Lack::Missing(file)) => missed = Some(file),
            }
        }
    }

    /// The file that says this root holds a copy of `table` (DISK 2.9).
    fn note(&self, table: &str) -> PathBuf {
        self.root.join(DATA).join(HELD).join(folder_name(table))
    }

    /// Notes for good that this root holds a copy of `table`, whose id is
    /// `id`: called before any copy of it opens here under that id (DISK
    /// 2.9). A note of another id is of a table dropped since (`gone.rs`).
    ///
    /// # Errors
    /// The disk's error.
    fn remember(&self, table: &str, id: [u8; 16]) -> io::Result<()> {
        let note = self.noted_id(table)?;
        if note == Some(id) {
            return Ok(());
        }
        let (d, data) = (&*self.disk, self.root.join(DATA));
        let held = data.join(HELD);
        make_dir(d, &held)?;
        make_file(d, &self.note(table), self.word, &id, note.is_some())?;
        self.seen().insert(String::from(table), id);
        d.sync_dir(&held)?;
        d.sync_dir(&data)
    }

    /// The tables noted here, as this start found or made the notes.
    fn seen(&self) -> MutexGuard<'_, BTreeMap<String, [u8; 16]>> {
        self.noted.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The id of the copy of `table` that this root notes, or did since this
    /// start; none for one dropped since, whose folder was moved. With one, a
    /// group's folder with no hold or no `start` was deleted, in part or whole.
    pub(crate) fn noted(&self, table: &str) -> io::Result<Option<[u8; 16]>> {
        let Some(id) = self.noted_id(table)? else { return Ok(None) };
        Ok((!self.moved(table, id)?).then_some(id))
    }

    /// The id this root notes for `table`, or did since this start: a delete
    /// may take the note too. Off, no note is read.
    fn noted_id(&self, table: &str) -> io::Result<Option<[u8; 16]>> {
        if let Some(note) = found(self.disk.read_small(&self.note(table)))? {
            self.seen().insert(String::from(table), note.try_into().unwrap_or_default());
        }
        Ok(rule!("disk-incarnation.2/note", self.seen().get(table).copied(), off = None))
    }

    /// Makes `table`'s folder and its groups' where they are not there, and
    /// flushes each into its parent, one found there too: a taker killed
    /// before its flush leaves a name the power may still take. Nothing for
    /// a table with a hold and a `start` in each group, which are written
    /// after this. False when a folder went under it.
    ///
    /// # Errors
    /// The refusal of a table noted here whose folder is not whole; the
    /// disk's error.
    fn make(&self, table: &str) -> Result<bool, Error> {
        let (d, data, own) = (&*self.disk, self.root.join(DATA), self.table(table));
        // Before the lists: another server may found the table meanwhile.
        let noted = self.noted_id(table)?;
        let mut gone = None;
        for g in 0..2 {
            let folder = self.folder(table, g);
            gone = gone.or(match found(d.list(&folder))? {
                None => Some(folder),
                Some(names) if holds(&names).is_empty() => Some(folder.join("hold-*")),
                Some(names) if starts(&names).is_empty() => Some(folder.join("start-*")),
                Some(_) => None,
            });
        }
        let Some(gone) = gone else { return Ok(true) };
        // Now, since a drop may have moved it after the note was read.
        if noted.map(|id| self.moved(table, id)).transpose()? == Some(false) {
            let gone = if found(d.file_id_of(&own))?.is_some() { &gone } else { &own };
            return Err(missing(table, &gone.display().to_string()));
        }
        make_dir(d, &data)?;
        let under = || {
            for folder in [&own, &self.folder(table, 0), &self.folder(table, 1)] {
                make_dir(d, folder)?;
            }
            d.sync_dir(&data)?;
            d.sync_dir(&own)
        };
        Ok(found(under())?.is_some())
    }

    /// Step 1 for group `g`: its new hold, put in `made`. One of a table
    /// taken `whole` after group 0's waits for no holder, and no free group
    /// of such a table for its turn (DISK 2.14).
    fn hold(
        &self,
        table: &str,
        g: u16,
        whole: bool,
        made: &mut Vec<Made>,
        pace: &mut Pace,
        says: Says<'_>,
    ) -> Result<Tried, Error> {
        let named = self.folder(table, g);
        loop {
            let Some(open) = found(self.disk.open_read(&named))? else { return Ok(Tried::Beaten) };
            let folder = at(&open);
            let Some(names) = found(self.disk.list(&folder))? else { return Ok(Tried::Beaten) };
            let n = holds(&names).last().copied().unwrap_or(0);
            if n > 0 {
                match self.judge(&folder, (g, n), &names, pace)? {
                    Judged::Changed => continue,
                    Judged::Live(address) if !whole || made.is_empty() => {
                        // What does not read is found by the take.
                        let s = self.standing(table, g).ok().flatten();
                        let follows = s.and_then(|_| self.kept(table).ok()?);
                        let followed = follows.is_some();
                        pace.held(g);
                        (says.waiting)(g, Some(Waits { hold: n, address, follows }));
                        return Ok(Tried::Waits(followed));
                    }
                    Judged::Live(_) | Judged::Gone => {}
                }
            }
            // Nobody's turn comes before a table is founded.
            let shared = || !whole && matches!(self.kept(table), Ok(Some(_)));
            if shared() && pace.turn(g, self.dials.turn_ns) && !(says.mine)(g) {
                return Ok(Tried::Waits(false));
            }
            // Beaten at group 0, it takes nothing from its new holder.
            if !self.looks(made.iter().map(|m| &m.eye))? {
                return Ok(Tried::Beaten);
            }
            let (own, above) = (format!("hold-{}", n + 1), format!("hold-{}", n + 2));
            let line = hold_line(self.word, clock::wall_ns());
            // `dir-lease.1`: one atomic step. Off, a hold another start
            // made at the name is written over.
            let over = rule!("dir-lease.1", false, off = true);
            // The folder may be deleted under it, or a start that judged
            // this one hung may delete its side file.
            let handle = match found(make_file(&*self.disk, &folder.join(&own), self.word, line.as_bytes(), over))? {
                Some(Some(h)) => h,
                Some(None) => continue,
                None => return Ok(Tried::Beaten),
            };
            self.disk.sync_dir(&folder)?;
            // By path: a look sees a folder deleted, moved or made again.
            let eye = Eye { above: named.join(above), own: named.join(own), id: self.disk.file_id(&handle)? };
            // `.13`: listing and making are two steps, and old holds are
            // deleted, so a make can land below the true holder: the take
            // is beaten, as by a delete of the folder. Off, it holds
            // whatever came above it.
            let highest = holds(&self.disk.list(&folder)?).last() == Some(&(n + 1));
            let end = wire::num::len64(line.as_bytes());
            made.push(Made { group: g, n: n + 1, folder: open, handle, end, eye });
            return Ok(if rule!("dir-lease.13", highest, off = true) { Tried::Made } else { Tried::Beaten });
        }
    }

    /// Judges hold `n` of `folder`, whose files are `names`: free when gone,
    /// let go, torn, this start's own, or its start gone; else as its
    /// start's record says.
    fn judge(&self, folder: &Path, (g, n): (u16, u64), names: &[String], pace: &mut Pace) -> Result<Judged, Error> {
        let Some(bytes) = hold_of(&*self.disk, folder, n)? else { return Ok(Judged::Changed) };
        Ok(match read_hold(&bytes) {
            // A hold is made whole, so one that does not read is damaged,
            // and names no holder to wait for.
            None => Judged::Gone,
            Some((w, left)) => {
                // A taker condemned before it wrote a `start`: a flush of a
                // file it read failed. One's with a `start` is seen as its
                // lines are read.
                if !names.contains(&start_name(n, w)) {
                    self.sound(w)?;
                }
                if let (Some((at, _)), true) = (left, w == self.word) {
                    pace.left(g, clock::wall_ns().saturating_sub(at), self.dials.turn_ns);
                }
                if left.is_some() || w == self.word {
                    return Ok(Judged::Gone);
                }
                let record = self.log().join(word_name(w));
                judge_start(&*self.disk, &self.me, self.dials, &record).map_err(|e| unread(&record, &e))?
            }
        })
    }

    /// Steps 2 to 5 on the groups held: the table taken, or `None` when a
    /// look found the take beaten.
    fn stand(
        &self,
        table: &str,
        made: &[Made],
        (own_from, mut early): (u64, Option<GroupsRead>),
        says: Says<'_>,
    ) -> Result<Option<Vec<(Start, Log)>>, Error> {
        let mut missed = None;
        loop {
            let groups: Vec<_> = made.iter().map(|m| (m.group, at(&m.folder), m.n)).collect();
            match early.take().unwrap_or_else(|| self.read_groups(table, &groups, says)) {
                Ok(read) => return self.write(table, made, read, own_from),
                Err((g, Lack::Stop(e))) => return Err(e.of(g)),
                // A taker above may have deleted it: a look, then the
                // newest `start` read again.
                Err((g, Lack::Missing(file))) => {
                    if !self.looks(made.iter().map(|m| &m.eye))? {
                        return Ok(None);
                    }
                    if missed.as_ref() == Some(&file) {
                        return Err(missing(table, &file).of(g));
                    }
                    missed = Some(file);
                }
            }
        }
    }

    /// A look (DISK 2.5) at each hold of `eyes`: whether all still hold.
    ///
    /// # Errors
    /// The disk's error.
    pub fn looks<'a>(&self, eyes: impl IntoIterator<Item = &'a Eye>) -> io::Result<bool> {
        for eye in eyes {
            if !eye.holds(&*self.disk)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Steps 2 and 3 for `groups`, each its number, its folder and its hold:
    /// what its newest `start` below the hold names, and the rows of its
    /// lines past the saved rows' mark, or its follower's line; each log file
    /// past the mark flushed. Why not comes with the one group whose read says
    /// so.
    fn read_groups(&self, table: &str, groups: &[(u16, PathBuf, u64)], says: Says<'_>) -> GroupsRead {
        let one = |g: u16| move |lack: Lack| (Some(g), lack);
        // The table's id is group 0's to say, which another start may hold.
        let mut mark = Table::None;
        if let Some(&(g @ 1.., ..)) = groups.first() {
            let start = self.newest(table, &self.folder(table, 0), u64::MAX).map_err(one(g))?;
            mark = start.map_or(Table::None, |s| s.table);
        }
        let mut named = Vec::new();
        for of in groups {
            named.push(self.named(table, of, &mut mark, says).map_err(one(of.0))?);
        }
        let mut reads = Reads::of(named.iter().flat_map(|n| n.rest.clone()).collect());
        reads.reach = named.iter().filter_map(|n| n.seen.as_ref()?.reach).collect();
        let read = |n: Named| {
            let g = n.g;
            self.rows_of(n, &mut reads).map_err(one(g))
        };
        let out = named.into_iter().map(read).collect::<Result<_, _>>()?;
        for h in &reads.files {
            let bad = |e| self.condemn(&format!("a flush of a log file read failed: {e}"));
            self.disk.sync_data(h).map_err(|e| (None, bad(e).into()))?;
        }
        Ok((mark, out))
    }

    /// What the newest `start` of group `g` names, its folder and its hold
    /// with it; `mark` is the table's id, which group 0's says.
    fn named(
        &self,
        table: &str,
        (g, folder, top): &(u16, PathBuf, u64),
        mark: &mut Table,
        says: Says<'_>,
    ) -> Result<Named, Lack> {
        let (g, start) = (*g, self.newest(table, folder, *top)?);
        // Deleted since this take's makes: by the holder above it, or by an
        // `rm -rf` under way.
        if start.is_none() && self.noted(table)?.is_some() {
            return Err(Lack::missing(&self.folder(table, g).join("start-*")));
        }
        if g == 0 {
            *mark = start.as_ref().map_or(Table::None, |s| s.table);
        }
        let (Some(s), Some(resource)) = (start.as_ref(), id_of(*mark)) else {
            // With no id yet the table has no row to read.
            let (lines, past, rest) = Default::default();
            return Ok(Named { g, start, saved: None, lines, past, rest, seen: None });
        };
        let group = wire::tape::Group { resource, group: g };
        let find = |f| SavedRows::find(&*self.disk, folder, f, group, self.member);
        let saved = s.saved.map(find).transpose()?;
        let lines = ranges_of(s, let_go_of(&*self.disk, folder, s.hold)?);
        let past = saved.as_ref().and_then(|s| after(&lines, s.place())).unwrap_or_else(|| lines.clone());
        let followed = (says.seen)(g).filter(|seen| seen.group == group);
        let on = followed.and_then(|seen| Some((seen.rest(&lines)?, seen)));
        let (rest, seen) = on.unwrap_or_else(|| (past.clone(), Seen::of(group, saved.as_ref())));
        Ok(Named { g, start, saved, lines, past, rest, seen: Some(seen) })
    }

    /// The rows of the group `n` is of.
    fn rows_of(&self, n: Named, reads: &mut Reads) -> Result<Stood, Lack> {
        let Named { g, start, saved, lines, past, rest, seen } = n;
        let Some(mut seen) = seen else {
            return Ok((start, Vec::new(), Log { rows: Some(Vec::new()), ..Log::default() }));
        };
        for r in &past {
            self.sound(r.word)?;
        }
        let by_file = |r: &Range| by_file(self, r).map_err(|e| unread_log(r.word, e.into()));
        // The lines that are not read are named again, and the ones the mark
        // is in, whatever they hold after it.
        let (mut named, mut files, mut rows, mut last) = (Vec::new(), Vec::new(), Vec::new(), None);
        let below = lines.len() - rest.len();
        for r in &lines[..below] {
            named.push(*r);
            files.extend(by_file(r)?);
        }
        for (whole, r) in lines[below..].iter().zip(&rest) {
            let (got, hi) = reads.read((&*self.disk, &self.log(), self.member), r, seen.group.resource, g)?;
            // Any other range that holds none of the group's rows is not
            // named again.
            if !got.is_empty() || whole != r {
                let whole = Range { hi, ..*whole };
                named.push(whole);
                files.extend(by_file(&whole)?);
            }
            last = got.last().map(|row: &Row| (r.word, row.chain)).or(last);
            rows.extend(got);
        }
        // Those its follower read are flushed too.
        for r in past.iter().filter(|r| rest != past && r.lo <= r.hi) {
            for path in by_file(r)?.iter().map(|f| f.path(&self.log())) {
                if !reads.files.iter().any(|h| h.path() == path) {
                    let h = found(self.disk.open_read(&path)).map_err(|e| unread_log(r.word, e.into()))?;
                    reads.files.push(h.ok_or_else(|| Lack::missing(&path))?);
                }
            }
        }
        seen.reads(&rows, last)?;
        let (rows, seen) = ((rest == past).then_some(rows), seen.place.is_some().then_some(seen));
        Ok((start, named, Log { rows, files, saved: saved.map(Arc::new), seen }))
    }

    /// The newest `start` of `folder` at or below hold `n`, read; `None`
    /// for a group with none yet.
    fn newest(&self, table: &str, folder: &Path, n: u64) -> Result<Option<Start>, Lack> {
        let names = found(self.disk.list(folder))?.unwrap_or_default();
        let Some(&(m, w)) = starts(&names).iter().rev().find(|(m, _)| *m <= n) else { return Ok(None) };
        let path = folder.join(start_name(m, w));
        let read = found(self.disk.open_read(&path).and_then(|h| self.disk.read_all(&h)));
        let Some(bytes) = read.map_err(|e| unread(&path, &e))? else { return Err(Lack::missing(&path)) };
        match read_start(&bytes) {
            Ok(s) if s.name != table => Err(alias(&self.table(table), &s.name, table).into()),
            Ok(s) if s.hold == m && s.word == w => Ok(Some(s)),
            Err(_) if head_of(&bytes, start::FILE_KIND, start::VERSION) == Head::Other => {
                Err(Refusal::Version(shown(&path).display().to_string()).named().into())
            }
            _ => Err(Refused::journal_unreadable(format!("{} does not read", shown(&path).display())).into()),
        }
    }

    /// Steps 4 and 5: each group's `start` written whole, then a look, then
    /// the old holds and `start` files deleted.
    fn write(
        &self,
        table: &str,
        made: &[Made],
        (mut mark, read): Groups,
        own_from: u64,
    ) -> Result<Option<Vec<(Start, Log)>>, Error> {
        // A take that reads its candidate's first entry keeps the id
        // (DISK 2.9).
        if let (Table::Candidate(c), Some((.., log))) = (mark, read.first()) {
            if log.seen.as_ref().is_some_and(|s| s.group.resource == c && s.group.group == 0 && s.kept.first()) {
                mark = Table::Kept(c);
            }
        }
        // Where an older fero left none, or this take is the first to keep it.
        if let Table::Kept(id) = mark {
            if found(self.remember(table, id))?.is_none() {
                return Ok(None);
            }
        }
        let mut starts = Vec::new();
        for (m, (s, named, mut log)) in made.iter().zip(read) {
            // The highest: a save's may be later than the rows past its mark.
            let of = s.as_ref().map_or_else(Default::default, |s| ((s.term, s.vote), s.commit));
            let rows = log.seen.as_ref().map_or(of, |s| s.hard);
            let ((term, vote), commit) = (of.0.max(rows.0), of.1.max(rows.1));
            let start = Start {
                header: Header { epoch: self.word, member: self.member },
                name: String::from(table),
                copy: self.member,
                table: mark,
                hold: m.n,
                word: self.word,
                term,
                vote,
                commit,
                saved: s.as_ref().and_then(|s| s.saved),
                ranges: named,
                own_from,
            };
            // The folder may be deleted under it, as in the take's step 1.
            if found(self.put(&at(&m.folder), &start))?.is_none() {
                return Ok(None);
            }
            // This start's own lines, none yet.
            log.files.extend(ranges_of(&start, Some(own_from.saturating_sub(1))).pop().map(File::of));
            starts.push((start, log));
        }
        if !self.looks(made.iter().map(|m| &m.eye))? {
            return Ok(None);
        }
        for m in made {
            self.tidy(&at(&m.folder), m.n)?;
        }
        Ok(Some(starts))
    }

    /// Writes `s` as `folder`'s `start-<hold>-<word>`, whole (`.16`): a side
    /// name, a flush, a rename, the folder flushed. Off, in place, with no
    /// flush.
    fn put(&self, folder: &Path, s: &Start) -> io::Result<()> {
        let mut bytes = Vec::new();
        put_start(&mut bytes, s);
        let name = start_name(s.hold, s.word);
        let d = &*self.disk;
        if !rule!("dir-lease.16", true, off = false) {
            found(d.remove_file(&folder.join(&name)))?;
            return d.write_all_at(&d.create_new(&folder.join(&name))?, 0, &bytes);
        }
        make_file(d, &folder.join(name), s.word, &bytes, true)?;
        d.sync_dir(folder)
    }

    /// The old holds and `start` files below hold `n`, deleted lowest
    /// number first, never the highest (`dir-lease.18`: highest first, a
    /// holder at a lower number would find no hold above its own), and the
    /// side files of starts that do not look live. No flush: a name that a
    /// power cut brings back is below the highest, and the next take's.
    fn tidy(&self, folder: &Path, n: u64) -> io::Result<()> {
        let names = self.disk.list(folder)?;
        let mut old: Vec<(u64, u8, String)> = starts(&names)
            .into_iter()
            .filter(|&(m, _)| m < n)
            .map(|(m, w)| (m, 0, start_name(m, w)))
            .chain(holds(&names).into_iter().filter(|&m| m < n).map(|m| (m, 1, format!("hold-{m}"))))
            .collect();
        let saves = found(self.disk.list(&folder.join(FOLDER)))?.unwrap_or_default();
        let saves = saves.into_iter().filter(|name| self.left(name)).map(|name| format!("{FOLDER}/{name}"));
        let sides: Vec<String> = names.into_iter().filter(|name| self.left(name)).chain(saves).collect();
        old.extend(sides.into_iter().map(|name| (0, 0, name)));
        old.sort_unstable();
        for (_, _, name) in &old {
            found(self.disk.remove_file(&folder.join(name)))?;
        }
        Ok(())
    }

    /// Whether `name` is a side file's ([`make_file`]) whose start does not
    /// look live; no, for one whose start's record does not read.
    fn left(&self, name: &str) -> bool {
        side_word(name).is_some_and(|w| {
            let record = self.log().join(word_name(w));
            matches!(live_now(&*self.disk, &self.me, self.dials, &record), Ok(None))
        })
    }

    /// Deletes the side files that starts killed in the middle of a make left
    /// of `project`, the root's id, their records and a table's note: each
    /// as old as a lease, since the first three are made before the start
    /// has a record. One that cannot be deleted harms nothing.
    pub fn sweep(&self) {
        let (d, data) = (&*self.disk, self.root.join(DATA));
        let old = |path: &Path| {
            let made = d.open_read(path).and_then(|h| d.modified_ns(&h));
            made.is_ok_and(|ns| clock::wall_ns().saturating_sub(ns) > self.dials.lease_ns)
        };
        let folders = [(self.root.clone(), "project-"), (data.join(HELD), "#"), (self.log(), ""), (data, "#id-")];
        for (folder, first) in folders {
            for name in d.list(&folder).unwrap_or_default() {
                let path = folder.join(&name);
                if name.starts_with(first) && self.left(&name) && old(&path) {
                    let _ = d.remove_file(&path);
                }
            }
        }
    }

    /// Group `g`'s rows of resource `id` in a file's `lines`, read once by
    /// `reads` for both groups (a restore's or a read-back's, SHELL 2.6).
    ///
    /// # Errors
    /// As [`Takes::take`]'s read: a file that is gone is
    /// `journal-unreadable`.
    pub(crate) fn rows(&self, reads: &mut Reads, lines: &Range, id: [u8; 16], g: u16) -> Result<Vec<Row>, Error> {
        match reads.read((&*self.disk, &self.log(), self.member), lines, id, g) {
            Ok((rows, _)) => Ok(rows),
            Err(Lack::Stop(e)) => Err(e),
            Err(Lack::Missing(file)) => {
                let why = format!("a file this start's take named, {file}, is not there");
                Err(Refused::journal_unreadable(why).into())
            }
        }
    }

    /// The tables of this root and each one's id as group 0's newest
    /// `start` marks it, read at a server start's boot for the ids it
    /// knows (DISK 2.9), rising by name: a table another start holds with
    /// them, whose take waits (2.10).
    ///
    /// # Errors
    /// The disk's error.
    pub fn known(&self) -> io::Result<Vec<(String, Table)>> {
        let data = self.root.join(DATA);
        let mut out = Vec::new();
        for entry in found(self.disk.list(&data))?.unwrap_or_default() {
            if own(&entry) {
                continue;
            }
            // One that does not read is its table's fault, which the take
            // finds (2.3).
            if let Ok(Some(s)) = newest_in(&*self.disk, &data.join(&entry).join("0")) {
                out.push((s.name, s.table));
            }
        }
        out.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(out)
    }

    /// Whether this start can follow the one of the record `path`: it runs
    /// in this boot, dead or alive, so what it wrote and has not flushed is
    /// there to read until both are gone.
    pub(crate) fn beside(&self, path: &Path) -> bool {
        self.apart
            && self
                .disk
                .read_small(path)
                .is_ok_and(|b| Record::read_start(&b).is_some_and(|(r, _)| r.who.boot == self.me.boot))
    }

    /// The live start that holds group `g` of `table` and that this one can
    /// follow (DISK 2.13): `None` until it wrote its `start`, for one of
    /// another boot, for this start's own, and where nothing is followed.
    ///
    /// # Errors
    /// As [`Takes::take`]'s read.
    pub(crate) fn standing(&self, table: &str, g: u16) -> Result<Option<Standing>, Lack> {
        if !self.apart {
            return Ok(None);
        }
        let folder = self.folder(table, g);
        let names = found(self.disk.list(&folder))?.unwrap_or_default();
        let Some(&n) = holds(&names).last() else { return Ok(None) };
        let own = folder.join(format!("hold-{n}"));
        let Some(id) = found(self.disk.file_id_of(&own))? else { return Ok(None) };
        let eye = Eye { above: folder.join(format!("hold-{}", n + 1)), own, id };
        let newest = match self.newest(table, &folder, n) {
            // A taker above deleted it since the list.
            Err(Lack::Missing(_)) if !eye.holds(&*self.disk)? => return Ok(None),
            newest => newest?,
        };
        let start = newest.filter(|s| s.hold == n && s.word != self.word);
        let Some(start) = start else { return Ok(None) };
        let record = self.log().join(word_name(start.word));
        let holder = live_now(&*self.disk, &self.me, self.dials, &record)?.filter(|_| self.beside(&record));
        Ok(holder.map(|h| Standing { address: h.address, eye, start }))
    }

    /// Another server start that holds group `g` of `table` and looks live
    /// now; none seen for a folder that does not read.
    #[must_use]
    pub fn holder(&self, table: &str, g: u16) -> Option<Holder> {
        let folder = self.folder(table, g);
        let top = *holds(&self.disk.list(&folder).ok()?).last()?;
        match read_hold(&hold_of(&*self.disk, &folder, top).ok()??)? {
            (w, None) if w != self.word => {
                live_now(&*self.disk, &self.me, self.dials, &self.log().join(word_name(w))).ok()?
            }
            _ => None,
        }
    }

    /// Notes that this root holds a copy of `table`, whose id is `id` (DISK
    /// 2.9); false as [`Takes::mark`].
    ///
    /// # Errors
    /// As [`Takes::mark`].
    pub fn note_copy(&self, table: &str, h: &Hold, id: [u8; 16]) -> io::Result<bool> {
        self.unless_lost(h, self.remember(table, id))
    }

    /// `done`, or false when it failed and a look finds `h` lost, as one
    /// whose folder was deleted: that failure is the group's alone.
    fn unless_lost(&self, h: &Hold, done: io::Result<()>) -> io::Result<bool> {
        match done {
            Err(e) if h.eye.holds(&*self.disk)? => Err(e),
            done => Ok(done.is_ok()),
        }
    }

    /// Writes the table's id `t` into the `start` of the group `h` holds
    /// (DISK 2.9), a kept one noted first; false when that failed and a look
    /// finds the group lost.
    ///
    /// # Errors
    /// The disk's error, on a group still held.
    pub fn mark(&self, table: &str, h: &mut Hold, t: Table) -> io::Result<bool> {
        let noted = match t {
            Table::Kept(id) => self.remember(table, id),
            _ => Ok(()),
        };
        let start = Start { table: t, ..h.start.clone() };
        self.rewrite(table, h, noted.map(|()| start))
    }

    /// `h`'s `start` written again as `start`, in the folder its hold stands
    /// in; false as [`Takes::mark`].
    fn rewrite(&self, table: &str, h: &mut Hold, start: io::Result<Start>) -> io::Result<bool> {
        let done = start.and_then(|start| {
            self.put(&at(&self.stands(table, h)?), &start)?;
            h.start = start;
            Ok(())
        });
        self.unless_lost(h, done)
    }

    /// Has a group's `start` name its saved rows `rows`, whole on the disk
    /// with their names, in the folder its hold stands in, with the copy's
    /// term and vote as the rows were cut (DISK 2.7). False when they are not
    /// this hold's, whose mark would be another's line, or as [`Takes::mark`].
    ///
    /// # Errors
    /// As [`Takes::mark`].
    pub fn saved(&self, table: &str, h: &mut Hold, rows: &SavedRows, (term, vote): (u64, u64)) -> io::Result<bool> {
        if h.n != rows.file.hold || rows.mark < h.start.own_from {
            return Ok(false);
        }
        let commit = h.start.commit.max(rows.file.index);
        let start = Start { saved: Some(rows.file), term, vote, commit, ..h.start.clone() };
        self.rewrite(table, h, Ok(start))
    }

    /// The folder of `h`'s group, open, in which the hold still stands.
    ///
    /// # Errors
    /// `NotFound` when it does not; the disk's error.
    pub(crate) fn stands(&self, table: &str, h: &Hold) -> io::Result<Handle> {
        let open = self.disk.open_read(&self.folder(table, h.group))?;
        if self.disk.file_id_of(&at(&open).join(format!("hold-{}", h.n)))? != h.eye.id {
            return Err(io::ErrorKind::NotFound.into());
        }
        Ok(open)
    }

    /// Lets `holds` go: `let-go <ns> upto=<chain>` after the line of each,
    /// then each flushed, so that none waits for another's flush (DISK 2.6).
    /// The first error is given, once each was tried.
    ///
    /// # Errors
    /// The disk's error.
    pub fn let_go<'a, I>(&self, holds: I, upto: u64) -> io::Result<()>
    where
        I: IntoIterator<Item = &'a Hold, IntoIter: Clone>,
    {
        self.end(holds.into_iter().map(|h| (&h.handle, h.end)), upto)
    }

    /// The let-go line of each open hold file, written at its first line's
    /// end.
    fn end<'a>(&self, holds: impl Iterator<Item = (&'a Handle, u64)> + Clone, upto: u64) -> io::Result<()> {
        let line = format!("let-go {} upto={upto}\n", clock::wall_ns());
        let written = holds.clone().map(|(h, end)| self.disk.write_all_at(h, end, line.as_bytes()));
        let written = written.fold(Ok(()), io::Result::and);
        holds.map(|(h, _)| self.disk.sync_data(h)).fold(written, io::Result::and)
    }
}

/// `config` for a folder of `other` that `table` would share: a file system
/// that does not tell the two names apart.
fn alias(folder: &Path, other: &str, table: &str) -> Error {
    Refused::config(format!(
        "the tables {other} and {table} would share the folder {}: this file system does not tell their names \
         apart, so open only one of them on this root",
        folder.display()
    ))
    .into()
}

/// The refusal of `table`, which stands on `file`, a file or a folder that
/// is not there: the table is broken, and no other (DISK 2.3).
fn missing(table: &str, file: &str) -> Error {
    Refused::journal_unreadable(format!(
        "{file} is not there, and this folder's copy of {table} stands on it: put it back from a backup taken with \
         its servers stopped. Only where servers with folders of their own hold copies, its servers may be stopped \
         and its data/ deleted, which drops its copy of every table"
    ))
    .into()
}

/// The refusal of a table that stands on `file`, which the disk cannot read:
/// the table is broken, and no other (DISK 2.3).
fn unread(file: &Path, e: &io::Error) -> Error {
    Refused::journal_unreadable(format!("{} does not read: {e}", shown(file).display())).into()
}

/// Hold `n` of `folder`, its bytes, if it is there.
fn hold_of(disk: &dyn Disk, folder: &Path, n: u64) -> Result<Option<Vec<u8>>, Error> {
    let path = folder.join(format!("hold-{n}"));
    found(disk.read_small(&path)).map_err(|e| unread(&path, &e))
}

/// Where hold `m` of `folder` was let go, if it was.
fn let_go_of(disk: &dyn Disk, folder: &Path, m: u64) -> Result<Option<u64>, Error> {
    Ok(hold_of(disk, folder, m)?.as_deref().and_then(read_hold).and_then(|(_, left)| Some(left?.1)))
}

/// `folder`'s newest `start`, read with no hold made; `None` for no such
/// folder, or one with none yet. One that is gone when it is opened went with
/// its folder, or a newer one took its place: the folder is listed again.
pub(crate) fn newest_in(disk: &dyn Disk, folder: &Path) -> io::Result<Option<Start>> {
    let mut before = None;
    loop {
        let names = match disk.list(folder) {
            Err(e) if matches!(e.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) => return Ok(None),
            names => names?,
        };
        let Some(&(m, w)) = starts(&names).last() else { return Ok(None) };
        let path = folder.join(start_name(m, w));
        match disk.open_read(&path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound && before.replace((m, w)) != Some((m, w)) => {}
            h => {
                let s = read_start(&disk.read_all(&h?)?);
                let bad = |e| io::Error::new(io::ErrorKind::InvalidData, format!("{}: {e:?}", path.display()));
                return s.map(Some).map_err(bad);
            }
        }
    }
}

/// The rows of every group of `table` under `root`, each group's as its
/// newest `start` names them, read with no hold made and nothing deleted;
/// read again when a highest hold changed meanwhile (DISK 2.11).
pub(crate) fn read(disk: &dyn Disk, root: &Path, table: &str) -> io::Result<Vec<Row>> {
    let bad = |why: String| io::Error::new(io::ErrorKind::InvalidData, why);
    let folder = |g: u16| root.join(DATA).join(folder_name(table)).join(g.to_string());
    let tops = || -> io::Result<Vec<Option<u64>>> {
        (0..2).map(|g| Ok(found(disk.list(&folder(g)))?.and_then(|n| holds(&n).last().copied()))).collect()
    };
    let log = root.join(DATA).join(LOG);
    loop {
        let before = tops()?;
        let (mut rows, mut id, mut reads) = (Vec::new(), None, Reads::default());
        for g in 0..2u16 {
            let Some(s) = newest_in(disk, &folder(g))? else { continue };
            if s.name != table {
                return Err(bad(alias(&folder(g), &s.name, table).to_string()));
            }
            if g == 0 {
                id = id_of(s.table);
            }
            let Some(id) = id else { break };
            let upto = let_go_of(disk, &folder(g), s.hold).map_err(|e| bad(e.to_string()))?;
            for r in &ranges_of(&s, upto) {
                match reads.read((disk, &log, s.header.member), r, id, g) {
                    Ok((got, _)) => rows.extend(got),
                    Err(Lack::Missing(f)) => return Err(bad(format!("{f}, which a start names, is not there"))),
                    Err(Lack::Stop(e)) => return Err(bad(e.to_string())),
                }
            }
        }
        if tops()? == before {
            return Ok(rows);
        }
    }
}

/// Each table group's newest `start` in the root at `root`, read as a
/// reader reads it (DISK 2.11): its group, by the table's id, its folder,
/// and the ranges it names, its taker's own last. A group with no id yet is
/// left out.
///
/// # Errors
/// The disk's; `InvalidData` for a `start` that does not read.
pub(crate) fn newest(disk: &dyn Disk, root: &Path) -> io::Result<Vec<(wire::tape::Group, PathBuf, Vec<Range>)>> {
    let data = root.join(DATA);
    let mut out = Vec::new();
    for t in found(disk.list(&data))?.unwrap_or_default().iter().filter(|t| !own(t)) {
        let mut id = None;
        for g in 0..2u16 {
            let folder = data.join(t).join(g.to_string());
            let Some(s) = newest_in(disk, &folder)? else { break };
            id = id.or(id_of(s.table));
            let Some(resource) = id else { break };
            out.push((wire::tape::Group { resource, group: g }, folder, ranges_of(&s, None)));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hold_line_reads_back_and_a_let_go_needs_its_upto() {
        let line = hold_line(0x0123_4567_89ab_cdef, 7);
        assert_eq!(line, "fero-hold 1 word=0123456789abcdef made=7\n");
        assert_eq!(read_hold(line.as_bytes()), Some((0x0123_4567_89ab_cdef, None)));
        let gone = format!("{line}let-go 9 upto=41\n");
        assert_eq!(read_hold(gone.as_bytes()), Some((0x0123_4567_89ab_cdef, Some((9, 41)))));
        for torn in [format!("{line}let-go 9 upto=4"), format!("{line}let-go 9\n")] {
            assert_eq!(read_hold(torn.as_bytes()), Some((0x0123_4567_89ab_cdef, None)), "{torn:?}");
        }
        for bent in ["", "fero-hold 1 word=0123456789abcdef made=7", "fero-hold 1 word=0123 made=7\n"] {
            assert_eq!(read_hold(bent.as_bytes()), None, "{bent:?}");
        }
    }
}
