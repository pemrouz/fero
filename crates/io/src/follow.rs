//! What this server start follows (spec/DISK.md 2.13): the groups of the
//! tables its app opened and another live start of its root holds.
//!
//! Following is a restore that does not end. The reader's thread, which
//! answers restores (`reader.rs`), reads what the holder's `start` names and
//! then the holder's own log as it grows ([`Tail`]), one tail for every table
//! of one holder. **It looks whether the hold still stands after each read
//! and before it gives the rows**: a line read before such a look was in the
//! file before any later taker read it, so every later holder stands on it.
//! Rows read before a look that fails are dropped.
//!
//! A group's place is the last line it was given. The next holder's `start`,
//! or this start's own once its take holds the table, names the lines the
//! place is in and those after it, so the group reads on from there; this
//! start's own ends the restore. A `start` that does not name the place, and
//! lines that do not read, end the restore as a table lost does: it is asked
//! for again.
//!
//! The holder does nothing for a follower and does not know it. The system
//! tells this start that a file grew ([`Wakes`]), and each holder is looked
//! at once a poll besides (`lease::Dials::poll_ns`).

use std::collections::{BTreeMap, BTreeSet};
use std::os::fd::{AsFd, AsRawFd};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use std::{io, mem};

use kernel::{Restore, Row};
use mio::unix::SourceFd;
use mio::{Events, Interest, Poll, Token, Waker};
use nix::sys::inotify::{AddWatchFlags, InitFlags, Inotify};
use rule::rule;
use wire::journal::Row as WireRow;
use wire::num::{ix64, len64};
use wire::start::{Range, Start};
use wire::tape::{Ends, Group};
use wire::Reader;

use crate::dir::{chain_of, segments};
use crate::disk::{found, FileId, Handle};
use crate::hold::{id_of, Standing, Takes};
use crate::look::{Eye, Told};
use crate::parts::{by_file, File};
use crate::port::Taker;
use crate::ranges::{after, ranges_of, Lack, Place, Reach, Reads};
use crate::read::{head_of, whole, Head, Refusal};
use crate::reader::{pieces, Step};
use crate::root::word_name;
use crate::saves::{Cursor, SavedRows};
use crate::seen::Seen;
use crate::segment::HEAD;
use crate::tables::{Held, Table, Tables};
use crate::Refused;

/// The most a turn reads of one log, so the asks that came meanwhile wait no
/// longer than it takes.
const TURN: u64 = 1 << 20;

/// The least between two reads of the logs, in nanoseconds, over more than
/// [`QUICK`] of them. A holder that writes without a pause is read a thousand
/// times a second and not at each of its writes, which took four times the
/// processor at 20,000 a second and slowed the holder on a full box; one that
/// writes now and then is read at once. Fixed: subscribers wait longer for a
/// delivery as it is (`deliver.wait.ms`).
pub(crate) const PACE_NS: u64 = 1_000_000;

/// The reads made at once after a pause: a write is a few of them, its entry
/// and then the row that says it is committed.
pub(crate) const QUICK: u64 = 4;

/// What a tail first reads of a log that grew, and twice as much each time
/// more is there: a log file is made at its full size, so a read of far more
/// than came copies its empty rest.
const ROOM: usize = 16 << 10;

/// Each group followed, by the restore it answers, and the logs read for
/// them, by the word of the start that writes each.
#[derive(Debug, Default)]
pub(crate) struct Follower {
    follows: BTreeMap<Group, Follow>,
    tails: BTreeMap<u64, Tail>,
    /// When every hold is next looked at, whatever was read.
    looks: u64,
    /// The addresses of the holders, as last given.
    holders: BTreeSet<String>,
    out: Turn,
}

/// One group followed.
#[derive(Debug)]
struct Follow {
    /// Its table's name.
    name: String,
    restore: Restore,
    /// The number of the next row given.
    next: u64,
    /// What the lines given say: its take goes on from there.
    seen: Arc<Mutex<Seen>>,
    /// The holder the kernel was told of last, by its word and its address:
    /// none once told that the group comes here.
    holder: Option<(u64, String)>,
    at: Option<At>,
    /// The rows read and not yet given, and the last one's line.
    read: (Vec<Row>, Option<Place>),
    /// The log files that hold the lines given, and the last of those lines,
    /// for a reader of the log ([`Follower::files`]).
    files: Vec<File>,
    upto: u64,
    /// As [`crate::hold::Log::base`].
    base: Option<SavedRows>,
}

/// The hold a group is followed under.
#[derive(Debug)]
struct At {
    /// Its number.
    hold: u64,
    /// Its holder's word.
    word: u64,
    /// The first of its holder's lines the tail gives it.
    from: u64,
    eye: Eye,
    /// Its `start`, the file as read.
    file: (PathBuf, FileId),
    /// Whether the kernel was told all there was is read.
    told: bool,
}

/// What a turn gives.
#[derive(Debug, Default)]
pub struct Turn {
    /// Groups that must be told they are lost, before the steps.
    pub lost: Vec<Told>,
    /// The next steps of restores, each with the group it names.
    pub steps: Vec<(Group, Vec<Step>)>,
    /// Whether a log holds more that was not read yet.
    pub more: bool,
    /// What stops the server.
    pub failed: Option<Refused>,
}

/// A group followed, as its take left it.
enum Now {
    /// Another start's, under the hold of this number, or nobody's.
    Theirs(u64),
    /// This start's, its log still to be read; or not looked at yet.
    Comes,
    Ours(Arc<Held>),
    /// Lost or broken: the reads of it say so.
    Gone(bool),
    Stopped(Refused),
}

impl Follower {
    /// Whether anything is followed.
    pub(crate) fn any(&self) -> bool {
        !self.follows.is_empty()
    }

    /// When the holds are next looked at.
    pub(crate) const fn looks(&self) -> u64 {
        self.looks
    }

    /// The files of a group followed, the rows its log begins after, and the
    /// last line of them it was given.
    pub(crate) fn files(&mut self, group: Group) -> Option<(&mut Vec<File>, Option<&SavedRows>, u64)> {
        self.follows.get_mut(&group).map(|f| (&mut f.files, f.base.as_ref(), f.upto))
    }

    /// The addresses of the holders followed, when they changed since the last
    /// call.
    pub(crate) fn holders(&mut self) -> Option<&BTreeSet<String>> {
        let holders = self.follows.values().filter_map(|f| f.holder.as_ref());
        let holders: BTreeSet<&String> = holders.map(|(_, address)| address).collect();
        if holders.iter().copied().eq(&self.holders) {
            return None;
        }
        self.holders = holders.into_iter().cloned().collect();
        Some(&self.holders)
    }

    /// The groups lost since the last call.
    pub(crate) fn lost(&mut self) -> Vec<Told> {
        mem::take(&mut self.out.lost)
    }

    /// Follows the group of restore `r`, of table `name`, and gives its first
    /// step, which names the holder: asks of its rows go there from then on,
    /// however long the log is that the next turn reads. `None` while no start
    /// of the group stands to be read. A restore that this follower still
    /// answers for it, whose copy closed since, ends first.
    pub(crate) fn begin(&mut self, t: &Tables, name: &str, r: &Restore) -> Option<Vec<Step>> {
        let group = r.named();
        let stands = t.takes().standing(name, group.group);
        if matches!(stands, Ok(None)) {
            return None;
        }
        let mut steps = self.follows.remove(&group).map_or_else(Vec::new, |f| f.ends().1);
        let mut f = Follow::new(name, r);
        if let Ok(Some(s)) = stands {
            t.follows(name, group.group, &f.seen);
            steps.extend(f.follows(&s));
            self.follows.insert(group, f);
        } else {
            self.out.lost.push((f.name.clone(), group.group, t.unfollow(name, group.group)));
            steps.extend(f.ends().1);
        }
        Some(steps)
    }

    /// The saved rows of `group` do not read: false when it is not followed.
    pub(crate) fn unread(&mut self, t: &Tables, group: Group) -> bool {
        let Some(name) = self.follows.get(&group).map(|f| f.name.clone()) else { return false };
        self.over(group, t.unfollow(&name, group.group));
        true
    }

    /// Reads on under `s`: at first the saved rows it names; then the closed ranges past the place; and the
    /// holder's own lines, which its tail reads. False when `s` does not name
    /// the place.
    fn stand(&mut self, f: &mut Follow, takes: &Takes, s: Standing, reads: &mut Reads) -> Result<bool, Lack> {
        // Another table's, in the folder of one deleted.
        if id_of(s.start.table) != Some(f.restore.resource) {
            return Ok(false);
        }
        let mut steps = Vec::from_iter(f.follows(&s));
        let mut lines = ranges_of(&s.start, None);
        f.base = f.based(takes, &s.start, &lines)?;
        let place = f.seen().place;
        let mut rest = place.map_or_else(|| Some(lines.clone()), |_| f.seen().rest(&lines, f.base.as_ref()));
        if let (None, Some(file)) = (place, s.start.saved) {
            let (group, folder) = (f.restore.named(), takes.folder(&f.name, f.group()));
            let saved = SavedRows::find(&*takes.disk, &folder, file, group, takes.member)?;
            *f.seen() = Seen::of(group, Some(&saved));
            rest = after(&lines, saved.place()).or(rest);
            steps.push(Step::Next(Cursor::new(Arc::new(saved), 0, f.restore.applied[usize::from(f.group())])));
        }
        self.out.steps.push((f.restore.named(), steps));
        let Some(mut rest) = rest else { return Ok(false) };
        let (word, Some(open)) = (s.start.word, rest.last_mut()) else { return Ok(false) };
        let tail = self.tails.entry(word).or_insert(Tail { next: open.lo, file: None, ended: false });
        // What the tail passed by already is read here.
        let from = tail.next.max(open.lo);
        open.hi = from - 1;
        for r in &rest {
            f.upto = f.lines(takes, r, reads)?;
        }
        if let Some(own) = lines.last_mut() {
            own.hi = f.upto;
        }
        let files: io::Result<Vec<_>> = lines.iter().map(|r| by_file(takes, r)).collect();
        f.files = files?.into_iter().flatten().collect();
        f.at = Some(At { hold: s.start.hold, word, from, eye: s.eye, file: s.file, told: false });
        Ok(true)
    }

    /// One turn: each restore whose group's take is done ends, or, where
    /// another start holds the table now, reads on under it; each holder's
    /// log is read on, up to [`TURN`] of it; and the rows read are given,
    /// in pieces of at most `cap` bytes, once a look says their hold stands.
    /// `watch` is called with a log file read to its end, before a last read
    /// of it, and with what closes as its holder ends or lets a group go: the
    /// record of a start whose log is read first, and the hold of a group
    /// asked for (DISK 2.14).
    pub(crate) fn turn(&mut self, t: &Tables, cap: u64, now: u64, watch: &mut dyn FnMut(&Path, Until) -> bool) -> Turn {
        if !self.any() {
            self.tails.clear();
            return mem::take(&mut self.out);
        }
        let takes = t.takes();
        let all = now >= self.looks;
        if all {
            self.looks = now.saturating_add(takes.dials.poll_ns);
        }
        let mut over = BTreeMap::new();
        // Of one table's groups, which come together.
        let (mut reads, mut of) = (Reads::default(), None);
        for (group, mut f) in mem::take(&mut self.follows) {
            if of.replace(group.resource) != Some(group.resource) {
                reads = Reads::default();
            }
            let state = t.with(&f.name, f.group(), |t| match t {
                Table::Taking(None) => Now::Comes,
                Table::Taking(Some(w)) => Now::Theirs(w.hold),
                Table::Held(h) => Now::Ours(Arc::clone(h)),
                Table::Lost => Now::Gone(false),
                Table::Broken(_) => Now::Gone(true),
                Table::Stopped(r) => Now::Stopped(r.clone()),
            });
            let on = match state.unwrap_or(Now::Gone(false)) {
                Now::Comes => {
                    f.fell();
                    // However long ago a look found that the hold fell.
                    if f.holder.take().is_some() {
                        let ours = (f.name.clone(), f.group(), String::new());
                        self.out.steps.push((group, vec![Step::Follows(ours)]));
                    }
                    Ok(true)
                }
                Now::Theirs(met) => {
                    // Its take met a later hold, so this one fell, and its
                    // holder's others may have: the next holder is known
                    // before it writes a line.
                    if f.at.as_ref().is_some_and(|at| at.hold < met) {
                        f.fell();
                        self.looks = 0;
                    }
                    let next = || takes.standing(&f.name, f.group());
                    match if f.at.is_none() { next() } else { Ok(None) } {
                        Ok(Some(s)) => self.stand(&mut f, takes, s, &mut reads),
                        none => none.map(|_| true),
                    }
                }
                Now::Ours(h) => match f.held(takes, &h, &mut reads, cap) {
                    Ok(Some(steps)) => {
                        self.out.steps.push((group, steps));
                        continue;
                    }
                    none => none.map(|_| false),
                },
                Now::Gone(tell) => {
                    self.out.lost.extend(tell.then(|| (f.name.clone(), f.group(), String::new())));
                    self.out.steps.push(f.ends());
                    continue;
                }
                Now::Stopped(r) => {
                    self.out.failed = Some(r);
                    continue;
                }
            };
            match on {
                Ok(true) => {}
                Ok(false) => _ = over.insert(group, t.holder(&f.name, f.group())),
                Err(_) => _ = over.insert(group, t.unfollow(&f.name, f.group())),
            }
            self.follows.insert(group, f);
        }
        over.extend(self.read(t, all, watch));
        over.extend(self.give(t, all, cap));
        // First: a take must not go on past rows that were refused.
        for (group, address) in over {
            self.over(group, address);
        }
        for f in self.follows.values().filter(|f| f.read.0.is_empty()) {
            let tail = f.at.as_ref().and_then(|at| Some((at.word, self.tails.get(&at.word)?)));
            if let Some((word, Tail { next, file: Some((_, first, at)), .. })) = tail {
                f.seen().reach = Some(Reach { word, next: *next, first: *first, at: *at });
            }
        }
        if all {
            self.wants(t, now, watch);
        }
        let words: BTreeSet<u64> = self.follows.values().filter_map(|f| f.at.as_ref()).map(|at| at.word).collect();
        self.tails.retain(|word, _| words.contains(word));
        mem::take(&mut self.out)
    }

    /// The holder of a group followed is asked for it, where the share says so
    /// ([`Tables::wants`]): its hold is watched first, so the take looks as
    /// soon as it is let go; where the system cannot tell of that, nothing is
    /// asked, or the last holder would take it back first.
    fn wants(&mut self, t: &Tables, now: u64, watch: &mut dyn FnMut(&Path, Until) -> bool) {
        let read = self.follows.iter().filter_map(|(group, f)| Some((group, f, f.at.as_ref().filter(|at| at.told)?)));
        let Some(of) = t.wants(now, read.clone().map(|(g, f, at)| (at.word, (f.name.clone(), g.group)))) else {
            return;
        };
        if let Some((group, _, at)) = read.into_iter().find(|(g, f, _)| f.name == of.0 && g.group == of.1) {
            if watch(&at.eye.own, Until::Closed) {
                self.out.steps.push((*group, vec![Step::Wants(of)]));
            }
        }
    }

    /// Reads each log on, each row to the group it is of; with `all` each is
    /// checked to be at its end. The groups whose lines do not read, each with
    /// its holder's address.
    fn read(&mut self, t: &Tables, all: bool, watch: &mut dyn FnMut(&Path, Until) -> bool) -> Vec<(Group, String)> {
        let mut over = Vec::new();
        for (&word, tail) in &mut self.tails {
            let follows = &mut self.follows;
            let mut see = |row: &WireRow<'_>| {
                let f = follows.get_mut(&row.group);
                let f = f.filter(|f| f.at.as_ref().is_some_and(|at| at.word == word && row.chain >= at.from));
                f.is_none_or(|f| Row::of(row).map(|row| f.reads(word, vec![row])).is_some())
            };
            match tail.read((t.takes(), word), all, watch, &mut see) {
                Ok(more) => self.out.more |= more,
                Err(_) => {
                    let on = self.follows.iter().filter(|(_, f)| f.at.as_ref().is_some_and(|at| at.word == word));
                    over.extend(on.map(|(group, f)| (*group, t.unfollow(&f.name, f.group()))));
                }
            }
        }
        over
    }

    /// Gives what was read and looked at. With `all` each hold is looked at.
    /// The groups whose follow is over, as rows from another server replaced
    /// their holder's copy, or as their rows do not chain: each as
    /// [`Follower::read`]'s.
    fn give(&mut self, t: &Tables, all: bool, cap: u64) -> Vec<(Group, String)> {
        let mut over = Vec::new();
        for (group, f) in &mut self.follows {
            let Some(at) = &mut f.at else { continue };
            let end = self.tails.get(&at.word).is_some_and(|tail| tail.ended);
            // A group with no line yet is told nothing: its first is on its
            // way, or a later holder's saved rows go before it.
            let says = !f.read.0.is_empty() || end && !at.told && seen(&f.seen).place.is_some();
            if !says && !all {
                continue;
            }
            let on = match f.look(t.takes()) {
                Ok(Some(true)) => says,
                Ok(None) => {
                    f.fell();
                    // Its holder's others may have fallen with it.
                    self.looks = 0;
                    false
                }
                lacks => {
                    let read = lacks.is_ok();
                    let holder = if read { t.holder(&f.name, f.group()) } else { t.unfollow(&f.name, f.group()) };
                    over.push((*group, holder));
                    false
                }
            };
            let Some(at) = f.at.as_mut().filter(|_| on) else { continue };
            at.told |= end;
            f.upto = f.upto.max(self.tails.get(&at.word).map_or(0, |tail| tail.next - 1));
            match f.pieces(cap, if end { Ends::Now } else { Ends::More }) {
                Some(steps) => self.out.steps.push((*group, steps)),
                None => over.push((*group, t.unfollow(&f.name, f.group()))),
            }
        }
        over
    }

    /// Follows `group` no more: its restore ends, and it is told lost, held by
    /// the start at `address`, so it is asked for again.
    fn over(&mut self, group: Group, address: String) {
        let Some(f) = self.follows.remove(&group) else { return };
        self.out.lost.push((f.name.clone(), group.group, address));
        self.out.steps.push(f.ends());
    }
}

fn seen(s: &Mutex<Seen>) -> MutexGuard<'_, Seen> {
    s.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Follow {
    fn new(name: &str, r: &Restore) -> Follow {
        Follow {
            name: String::from(name),
            restore: r.clone(),
            next: 1,
            seen: Arc::new(Mutex::new(Seen::of(r.named(), None))),
            holder: None,
            at: None,
            read: (Vec::new(), None),
            files: Vec::new(),
            upto: 0,
            base: None,
        }
    }

    fn group(&self) -> u16 {
        self.restore.named().group
    }

    fn seen(&self) -> MutexGuard<'_, Seen> {
        seen(&self.seen)
    }

    /// The hold read under fell: what was read and not given is read again
    /// under the next.
    fn fell(&mut self) {
        (self.read, self.at) = (Default::default(), None);
    }

    /// The rows that the log of the group begins after, by its holder's
    /// `start`.
    fn based(&self, takes: &Takes, s: &Start, lines: &[Range]) -> Result<Option<SavedRows>, Lack> {
        let folder = takes.folder(&self.name, self.group());
        SavedRows::base(&*takes.disk, &folder, (s, lines), self.restore.named(), takes.member)
    }

    /// A look at the hold read under, after a read: `None` when it is over.
    /// Its `start` may be written again since: to name a save of its holder's
    /// copy, or rows from another server that replaced it (DISK 2.15). Where
    /// what is here lacks those it is false: a line after them came after that
    /// `start`, so none was given.
    fn look(&mut self, takes: &Takes) -> Result<Option<bool>, Lack> {
        let Some(at) = &self.at else { return Ok(None) };
        let holds = || at.eye.holds(&*takes.disk).unwrap_or(false);
        if !rule!("dir-lease.8/follow", holds(), off = true) {
            return Ok(None);
        }
        if found(takes.disk.file_id_of(&at.file.0)).ok().flatten() == Some(at.file.1) {
            return Ok(Some(true));
        }
        let stands = takes.standing(&self.name, self.group())?;
        let Some((s, at)) = stands.zip(self.at.as_mut()).filter(|(s, at)| s.start.hold == at.hold) else {
            return Ok(None);
        };
        at.file = s.file;
        let base = self.based(takes, &s.start, &ranges_of(&s.start, None))?;
        Ok(Some(self.seen().has(base.as_ref())))
    }

    /// The step that names the holder that `s` is of, unless the kernel is
    /// told of it.
    fn follows(&mut self, s: &Standing) -> Option<Step> {
        let holder = Some((s.start.word, s.address.clone()));
        (self.holder != holder).then(|| {
            self.holder = holder;
            Step::Follows((self.name.clone(), self.group(), s.address.clone()))
        })
    }

    /// Reads the closed range `r`; the last of its lines.
    fn lines(&mut self, takes: &Takes, r: &Range, reads: &mut Reads) -> Result<u64, Lack> {
        takes.sound(r.word)?;
        let root = (&*takes.disk, &*takes.log(), takes.member);
        reads.reach.extend(self.seen().reach);
        let (rows, last) = reads.read(root, r, self.restore.resource, self.group())?;
        self.reads(r.word, rows);
        Ok(last)
    }

    /// Takes in `rows`, lines of start `word`.
    fn reads(&mut self, word: u64, rows: Vec<Row>) {
        self.read.1 = rows.last().map(|row| (word, row.chain)).or(self.read.1);
        self.read.0.extend(rows);
    }

    /// The restore's last piece, with no row.
    fn ends(self) -> (Group, Vec<Step>) {
        let group = self.restore.named();
        (group, pieces(Vec::new(), self.next, 0, Ends::Last).into_iter().map(|p| Step::Boot(group, p)).collect())
    }

    /// The rows read, as the restore's next pieces, the last of them saying
    /// `end`; `None` when they do not chain.
    fn pieces(&mut self, cap: u64, end: Ends) -> Option<Vec<Step>> {
        let (rows, last) = mem::take(&mut self.read);
        self.seen().reads(&rows, last).ok()?;
        let first = self.next;
        self.next += len64(&rows);
        let named = self.restore.named();
        Some(pieces(rows, first, cap, end).into_iter().map(|p| Step::Boot(named, p)).collect())
    }

    /// This start holds the group: the rows past the place, as its take read
    /// them, end the restore. `None` when its lines do not name the place, or
    /// the table there is another's.
    fn held(&mut self, takes: &Takes, h: &Held, reads: &mut Reads, cap: u64) -> Result<Option<Vec<Step>>, Lack> {
        let (id, lines) = {
            let hold = h.hold();
            (id_of(hold.start.table), hold.start.ranges.clone())
        };
        // What the take read of them is not given again.
        let (none, base) = {
            let mut log = h.log();
            log.rows = None;
            (log.saved.is_none().then_some(lines.clone()), log.base.clone())
        };
        let rest = match self.seen() {
            seen if seen.place.is_none() => none,
            seen => seen.rest(&lines, base.as_deref()),
        };
        let Some(rest) = rest.filter(|_| id == Some(self.restore.resource)) else { return Ok(None) };
        self.read = Default::default();
        for r in &rest {
            self.lines(takes, r, reads)?;
        }
        Ok(self.pieces(cap, Ends::Last))
    }
}

/// A holder's log, read as it grows.
#[derive(Debug)]
struct Tail {
    /// The chain number of its next line.
    next: u64,
    /// The file that line is in, its first line and the byte the next starts
    /// at, once there is one.
    file: Option<(Handle, u64, u64)>,
    /// Whether the last read came to the log's end.
    ended: bool,
}

impl Tail {
    /// Reads on, up to [`TURN`] bytes, giving `see` each whole line in chain
    /// order, which says whether it reads: whether the log may hold more now.
    /// The holder may be writing the last line as it is read, so one that is
    /// not whole is not there yet. At the end `watch` is given the file, which
    /// is then read once more: a line written before the watch is not missed.
    /// It is given its start's record at first, which closes as the start ends.
    ///
    /// # Errors
    /// `journal-unreadable` for a line that is not whole with a later file
    /// after it, looked for the first time the end is reached and with `all`;
    /// `dir-version` for a file of another form.
    fn read(
        &mut self,
        (takes, word): (&Takes, u64),
        all: bool,
        watch: &mut dyn FnMut(&Path, Until) -> bool,
        see: &mut dyn FnMut(&WireRow<'_>) -> bool,
    ) -> Result<bool, Lack> {
        let path = |first: u64| takes.log().join(format!("{}-{first}", word_name(word)));
        let bad = |next: u64| {
            let why = format!("the row at chain {next} of the server start {} cannot be read", word_name(word));
            Lack::from(Refused::journal_unreadable(why))
        };
        let names = || segments(&*takes.disk, &takes.log(), word);
        let checks = all || !mem::replace(&mut self.ended, false);
        let (mut bytes, mut room, mut got, mut at_end) = (Vec::new(), ROOM, 0, 0);
        if self.file.is_none() {
            let first = names()?.iter().filter_map(|n| chain_of(n, word)).filter(|n| *n <= self.next).max();
            let Some(first) = first else { return Ok(false) };
            self.file = opened(takes, first, &path(first))?;
            self.next = first;
            let _ = watch(&takes.log().join(word_name(word)), Until::Closed);
        }
        while got < TURN {
            let Some((h, _, at)) = &mut self.file else { return Ok(false) };
            bytes.resize(room, 0);
            let n = takes.disk.read_at(h, *at, &mut bytes)?;
            let mut r = Reader::new(&bytes[..n]);
            let mut left = r.left();
            let short = loop {
                match r.log_row() {
                    Ok(row) if row.chain == self.next && whole(&row) => {
                        if !see(&row) {
                            return Err(bad(row.chain));
                        }
                        (self.next, left) = (row.chain + 1, r.left());
                    }
                    // Whether the bytes read end inside the row, or at its start.
                    row => break n == room && row == Err(wire::journal::Bad::Field(wire::Refused::PastEnd)),
                }
            };
            let used = len64(&bytes[..n]) - left;
            (*at, got) = (*at + used, got + used);
            if short {
                room *= 2;
                continue;
            }
            let later = path(self.next);
            if h.path() != later {
                if let Some(next) = opened(takes, self.next, &later)? {
                    self.file = Some(next);
                    continue;
                }
            }
            // No line came since the last time around, if this is not the first.
            at_end = if used == 0 { at_end + 1 } else { 1 };
            match at_end {
                1 => _ = watch(h.path(), Until::Grown),
                2 if checks && names()?.iter().any(|n| chain_of(n, word) > Some(self.next)) => {}
                2 => {
                    self.ended = true;
                    return Ok(false);
                }
                _ => return Err(bad(self.next)),
            }
        }
        Ok(true)
    }
}

/// The log file at `path`, at its first line, `first`; `None` for one that is
/// not there, or not yet whole.
fn opened(takes: &Takes, first: u64, path: &Path) -> Result<Option<(Handle, u64, u64)>, Lack> {
    let Some(h) = found(takes.disk.open_read(path))? else { return Ok(None) };
    let mut head = vec![0; ix64(u64::from(wire::file::HEADER))];
    let n = takes.disk.read_at(&h, 0, &mut head)?;
    match head_of(&head[..n], wire::journal::FILE_KIND, wire::journal::VERSION) {
        Head::Good(of) if of.member == takes.member => Ok(Some((h, first, HEAD))),
        Head::Torn => Ok(None),
        _ => Err(Refusal::Version(path.display().to_string()).named().into()),
    }
}

/// What a file is watched for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Until {
    /// Its next write.
    Grown,
    /// Its writer closes it: a start's record as the start ends, a hold as it
    /// is let go.
    Closed,
}

/// What wakes the reader's thread: an ask, a table that changed, and, while
/// anything is followed, a log file that grew or a new one. A system that
/// cannot tell of files leaves a follower to its polls.
#[derive(Debug)]
pub(crate) struct Wakes {
    poll: Poll,
    events: Events,
    files: Option<Inotify>,
}

const ASKED: Token = Token(0);
const GREW: Token = Token(1);

impl Wakes {
    /// The wakes, and what an ask wakes the thread by.
    pub(crate) fn new() -> io::Result<(Wakes, Taker)> {
        let poll = Poll::new()?;
        let waker = Waker::new(poll.registry(), ASKED)?;
        Ok((Wakes { poll, events: Events::with_capacity(4), files: None }, Taker::Poll(Arc::new(waker))))
    }

    /// Whether to tell of the files made in `log`.
    pub(crate) fn files(&mut self, log: &Path, on: bool) {
        if on == self.files.is_some() {
            return;
        }
        self.files = on.then(|| Inotify::init(InitFlags::IN_NONBLOCK | InitFlags::IN_CLOEXEC).ok()).flatten();
        if let Some(files) = &self.files {
            let made = AddWatchFlags::IN_CREATE | AddWatchFlags::IN_MOVED_TO;
            let _ = files.add_watch(log, made);
            let fd = files.as_fd().as_raw_fd();
            let _ = self.poll.registry().register(&mut SourceFd(&fd), GREW, Interest::READABLE);
        }
    }

    /// Tells once when `file` is grown, or its writer closes it: whether it
    /// will.
    pub(crate) fn watch(&self, file: &Path, until: Until) -> bool {
        self.files.as_ref().is_some_and(|files| {
            let told = match until {
                Until::Grown => AddWatchFlags::IN_MODIFY,
                Until::Closed => AddWatchFlags::IN_CLOSE_WRITE,
            };
            files.add_watch(file, told | AddWatchFlags::IN_ONESHOT).is_ok()
        })
    }

    /// Waits for one of them, `most` at most: whether a file watched was
    /// closed by its writer.
    pub(crate) fn wait(&mut self, most: Option<Duration>) -> bool {
        let _ = self.poll.poll(&mut self.events, most);
        let mut closed = false;
        if let (Some(files), true) = (&self.files, self.events.iter().any(|e| e.token() == GREW)) {
            while let Some(told) = files.read_events().ok().filter(|told| !told.is_empty()) {
                closed |= told.iter().any(|e| e.mask.contains(AddWatchFlags::IN_CLOSE_WRITE));
            }
        }
        closed
    }
}
