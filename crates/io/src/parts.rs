//! A part of a group's log, read from its files (spec/SHELL.md 2.2, 2.5):
//! a read-back's, and a piece for a reader below `flow`'s ring
//! (spec/LOG.md pick 5).
//!
//! Each file is looked over once, the newest as it grows, and what it holds
//! of the group is kept with it ([`File`]): the lowest and highest index,
//! the last cut, and a place to read on from in every [`STEP`] bytes of the
//! group's batches. So a read opens only the files that can touch its range
//! and starts near its first entry, and a reader far behind reads the log
//! once and not once a piece.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::io;
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};

use kernel::{Back, Row, RowBody};
use wire::journal::Row as WireRow;
use wire::rows::Body;
use wire::start::Range;
use wire::Reader;

use crate::dir::{chain_of, segments};
use crate::hold::Takes;
use crate::lease::Error;
use crate::read::{whole, Refusal};
use crate::root::word_name;
use crate::segment::HEAD;

/// The most bytes of batches a read-back's answer gives: the top part of
/// its range, at least one entry (SHELL 2.2), as the world's disk gives.
pub const BACK_MOST: u64 = 1 << 20;

/// How many bytes of a group's entries lie between two places kept for it:
/// a piece of [`BACK_MOST`] reads a quarter more than it gives, and a file
/// keeps few places.
pub const STEP: u64 = 1 << 18;

/// How much of a file a read takes at once.
const CHUNK: usize = 1 << 20;

/// A read-back's answer: the entries from `first` to the read-back's last,
/// each its index, its term and its batch, and each one's row (DISK 2.3
/// step 5).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackRead {
    /// The first entry's index.
    pub first: u64,
    /// Each entry: its index, its term and its batch.
    pub entries: Vec<(u64, u64, Vec<u8>)>,
    /// Each entry's row, by the number `Numbers` gives it.
    pub chains: Vec<u64>,
}

/// An entry as a read of the log keeps it by its index: its term, its row's
/// number ([`BackRead::chains`]), and its batch.
type Kept = (u64, u64, Vec<u8>);

/// How a read-back and a log read number a group's rows, over its lines in
/// the order read (DISK 2.3 step 5): those of one server start, `word`, by
/// their chain numbers, any other's by how far it stands into the others'
/// lines, laid end to end, each past every one before it. So no row's
/// number moves as more is read, and none need be read to number the rest.
#[derive(Debug, Default)]
pub(crate) struct Numbers {
    word: u64,
    others: u64,
    chain: u64,
}

impl Numbers {
    /// As start `word` numbers them.
    pub(crate) fn of(word: u64) -> Numbers {
        Numbers { word, ..Numbers::default() }
    }

    /// Whether the lines `r` are the start's own.
    pub(crate) fn own(&self, r: &Range) -> bool {
        r.word == self.word
    }

    /// What to add, wrapping, to a chain number of `r`, the next lines.
    pub(crate) fn past(&mut self, r: &Range) -> u64 {
        if self.own(r) {
            self.chain = r.hi;
            return self.others;
        }
        let before = self.chain.saturating_add(self.others);
        self.others = self.others.saturating_add(r.hi.saturating_add(1).saturating_sub(r.lo));
        before.wrapping_sub(r.lo.wrapping_sub(1))
    }
}

/// A place in a file to read on from: a row's first byte and its chain
/// number.
type Place = (u64, u64);

/// A log file that holds lines of a group's.
#[derive(Debug)]
pub struct File {
    /// Its first line's chain number, which names it.
    first: u64,
    /// Its lines that count.
    pub lines: Range,
    known: Known,
}

impl File {
    /// The file whose first line is `lines`' first.
    pub(crate) fn of(lines: Range) -> File {
        File { first: lines.lo, lines, known: Known::NONE }
    }

    /// Its path, in the folder `log`.
    pub(crate) fn path(&self, log: &Path) -> PathBuf {
        log.join(format!("{}-{}", word_name(self.lines.word), self.first))
    }
}

/// What a file's lines hold of the group, as far as it was looked over.
#[derive(Debug)]
struct Known {
    /// Where the rest starts: `None` before the first look.
    rest: Option<Place>,
    /// The lowest index its entries and cuts name, and the highest its
    /// entries name, or `u64::MAX` when a cut is there, since a cut drops
    /// every entry from its index on.
    span: (u64, u64),
    /// Its last cut's chain number, 0 for none: up to there an entry may
    /// yet go. And the lowest index a cut names, `u64::MAX` for none.
    cut: u64,
    gone: u64,
    /// Places to read on from, each by the index of the entry there, in
    /// index order: a cut drops those of the entries it drops.
    places: Vec<(u64, Place)>,
    /// The bytes of its entries since the last of them.
    since: u64,
}

impl Known {
    const NONE: Known =
        Known { rest: None, span: (u64::MAX, 0), cut: 0, gone: u64::MAX, places: Vec::new(), since: STEP };

    /// Takes in the row at byte `at`.
    fn see(&mut self, row: &WireRow<'_>, at: u64) {
        let (lo, hi) = match row.any_body() {
            Some(Body::Entry(e)) => (e.index, e.index),
            Some(Body::Member { index, .. }) => (index, index),
            Some(Body::Cut { index, .. }) => (index + 1, u64::MAX),
            _ => return,
        };
        self.span = (self.span.0.min(lo), self.span.1.max(hi));
        if hi == u64::MAX {
            self.places.retain(|p| p.0 < lo);
            (self.cut, self.gone, self.since) = (row.chain, self.gone.min(lo), STEP);
            return;
        }
        if self.since >= STEP {
            self.places.push((lo, (at, row.chain)));
            self.since = 0;
        }
        self.since += wire::num::len64(row.body);
    }

    /// Whether any of it is in the range from `first` to `last`.
    fn touches(&self, first: u64, last: u64) -> bool {
        self.span.0 <= last && self.span.1 >= first
    }

    /// The place to read the entry at `index` from, and those `back` places
    /// before it; `None` for the file's start.
    fn place(&self, index: u64, back: usize) -> Option<(u64, Place)> {
        let past = self.places.partition_point(|p| p.0 <= index);
        self.places.get(past.checked_sub(1 + back)?).copied()
    }
}

/// `r`'s lines, by the log files they are in.
pub(crate) fn by_file(takes: &Takes, r: &Range) -> io::Result<Vec<File>> {
    let mut out = vec![File::of(*r)];
    for n in segments(&*takes.disk, &takes.log(), r.word)?.iter().filter_map(|n| chain_of(n, r.word)) {
        let Some(f) = out.last_mut().filter(|_| n <= r.hi.max(r.lo)) else { break };
        if n <= r.lo {
            f.first = n;
        } else {
            f.lines.hi = n - 1;
            out.push(File::of(Range { lo: n, ..*r }));
        }
    }
    Ok(out)
}

/// Brings a group's `files` up to chain `mark`: the last, this start's own,
/// grows, and those made after it come.
///
/// # Errors
/// The disk's error.
pub(crate) fn grow(takes: &Takes, files: &mut Vec<File>, mark: u64) -> io::Result<()> {
    let Some(own) = files.last_mut().filter(|f| f.lines.hi < mark) else { return Ok(()) };
    let mut now = by_file(takes, &Range { hi: mark, ..own.lines })?.into_iter();
    match now.next() {
        Some(f) if own.lines.hi < own.lines.lo => *own = f,
        Some(f) => own.lines.hi = f.lines.hi,
        None => {}
    }
    files.extend(now);
    Ok(())
}

/// One read of a part: the range asked, and where its files' lines are.
pub(crate) struct Ask<'a> {
    /// The takes that gave the files.
    pub takes: &'a Takes,
    /// The group, and the first and last index.
    pub back: &'a Back,
    /// Files opened: a view for tests.
    pub opened: &'a Cell<u64>,
}

impl Ask<'_> {
    /// The entries of the range as the lines of `files` up to `mark` hold
    /// them, each index's last row, cuts applied: the lowest of them with
    /// `up`, else the top part, at most [`BACK_MOST`] bytes and at least one
    /// entry; `None` when an index it reaches is not there. A top part is
    /// read from the newest file back, until it is whole: a voter far behind
    /// is asked for a part at a time, so a part that read its whole range
    /// would make a catch-up cost its square. The lowest is read from the
    /// oldest file on.
    ///
    /// # Errors
    /// The disk's error, or a row that does not read.
    pub(crate) fn read(&self, files: &mut Vec<File>, up: bool, mark: u64) -> Result<Option<BackRead>, Error> {
        grow(self.takes, files, mark)?;
        let mut numbers = Numbers::of(self.takes.word);
        let past: Vec<u64> = files.iter().map(|f| numbers.past(&f.lines)).collect();
        if up {
            self.up(files.iter_mut().zip(past))
        } else {
            self.down(files.iter_mut().zip(past).rev())
        }
    }

    /// The top part, `files` from the newest back, each with what numbers
    /// its rows.
    fn down<'f>(&self, files: impl Iterator<Item = (&'f mut File, u64)>) -> Result<Option<BackRead>, Error> {
        let b = self.back;
        // The entries so far; and the lowest index a newer file cut, from
        // which an older one's are gone.
        let (mut kept, mut gone) = (BTreeMap::new(), u64::MAX);
        for (f, past) in files {
            self.look(f)?;
            if !f.known.touches(b.first, b.last) {
                continue;
            }
            // From the place a part's bytes before the last entry, or, where
            // cuts left fewer there, from further back: a place at or below
            // the first entry, or the file's start, reads all it holds.
            let mut back = 1 + usize::try_from(BACK_MOST / STEP).unwrap_or(4);
            loop {
                let near = f.known.place(b.last, back).filter(|p| p.0 > b.first);
                let from = near.or_else(|| f.known.place(b.first, 0));
                for (i, e) in self.entries((f, past), from, b.last, u64::MAX)?.into_iter().filter(|(i, _)| *i < gone) {
                    kept.entry(i).or_insert(e);
                }
                if let Some(first) = top(&kept, b) {
                    return Ok(Some(read_of(kept.split_off(&first), first)));
                }
                if near.is_none() {
                    break;
                }
                back *= 4;
            }
            gone = gone.min(f.known.gone);
        }
        Ok(None)
    }

    /// The lowest entries, `files` from the oldest on, each with what
    /// numbers its rows. A file past the piece is passed by.
    fn up<'f>(&self, files: impl Iterator<Item = (&'f mut File, u64)>) -> Result<Option<BackRead>, Error> {
        let b = self.back;
        let (mut kept, mut end) = (BTreeMap::new(), b.last);
        for (f, past) in files {
            self.look(f)?;
            if !f.known.touches(b.first, end) {
                continue;
            }
            kept.split_off(&f.known.gone);
            kept.extend(self.entries((f, past), f.known.place(b.first, 0), end, BACK_MOST)?);
            end = bottom(&kept, end);
            kept.split_off(&(end + 1));
        }
        Ok(kept.keys().next().copied().map(|first| read_of(kept, first)))
    }

    /// Looks over what it has not yet of a file.
    fn look(&self, f: &mut File) -> Result<(), Error> {
        let from = f.known.rest.unwrap_or((HEAD, f.first));
        if from.1 > f.lines.hi {
            return Ok(());
        }
        let mut known = std::mem::replace(&mut f.known, Known::NONE);
        known.rest = Some(self.walk(f, from, &mut |row, at| {
            known.see(row, at);
            Some(true)
        })?);
        f.known = known;
        Ok(())
    }

    /// A file's entries from the range's first to `last`, by index, each
    /// the last row's and numbered by `past`, read from the place `from` on,
    /// or from its start, until past its last cut it has `last` or more than
    /// `most` bytes of batches.
    fn entries(
        &self,
        (f, past): (&File, u64),
        from: Option<(u64, Place)>,
        last: u64,
        most: u64,
    ) -> Result<BTreeMap<u64, Kept>, Error> {
        let (mut own, mut bytes) = (BTreeMap::new(), 0);
        self.walk(f, from.map_or((HEAD, f.first), |p| p.1), &mut |row, _| {
            let mut done = false;
            match Row::of(row)?.body {
                RowBody::Cut { from } => {
                    own.split_off(&from);
                    bytes = own.values().map(|e: &Kept| wire::num::len64(&e.2)).sum();
                }
                body => {
                    if let Some((i, e)) = entry(body, row.chain.wrapping_add(past), self.back.first..=last) {
                        bytes += wire::num::len64(&e.2);
                        done = i == last;
                        own.insert(i, e);
                    }
                }
            }
            Some(row.chain < f.known.cut || !(done || bytes > most))
        })?;
        Ok(own)
    }

    /// Reads a file's lines that count, each whole, from a place on,
    /// [`CHUNK`] bytes at a time. `see` is given each of the group's with the
    /// byte it starts at, and says whether to go on, or `None` for one that
    /// does not read. The place after the last row read.
    fn walk(
        &self,
        f: &File,
        from: Place,
        see: &mut dyn FnMut(&WireRow<'_>, u64) -> Option<bool>,
    ) -> Result<Place, Error> {
        self.opened.set(self.opened.get() + 1);
        let path = f.path(&self.takes.log());
        let bad = |chain: u64| {
            let why = format!("the row at chain {chain} of {} cannot be read", path.display());
            Refusal::Tainted { groups: vec![(self.back.group.resource, self.back.group.group)], why }.named()
        };
        let h = self.takes.disk.open_read(&path)?;
        let (mut at, mut next) = from;
        let mut bytes = Vec::new();
        while next <= f.lines.hi {
            let had = bytes.len();
            let on = at + wire::num::len64(&bytes);
            bytes.resize(had + CHUNK, 0);
            let n = self.takes.disk.read_at(&h, on, &mut bytes[had..])?;
            bytes.truncate(had + n);
            let end = at + wire::num::len64(&bytes);
            let mut r = Reader::new(&bytes);
            while next <= f.lines.hi {
                let start = end - r.left();
                match r.log_row() {
                    Ok(row) if row.chain == next && whole(&row) => {
                        next += 1;
                        let ours = row.chain >= f.lines.lo && row.group == self.back.group;
                        if ours && !see(&row, start).ok_or_else(|| bad(row.chain))? {
                            return Ok((end - r.left(), next));
                        }
                    }
                    _ if n == 0 => return Err(bad(next).into()),
                    _ => break,
                }
            }
            let left = r.left();
            at = end - left;
            bytes.drain(..bytes.len() - usize::try_from(left).unwrap_or(0));
        }
        Ok((at, next))
    }
}

/// Where `b`'s top part starts in `kept`: down from its last with no index
/// missing, to its first or to where one more entry would pass
/// [`BACK_MOST`]. None while `kept` cannot say.
fn top(kept: &BTreeMap<u64, Kept>, b: &Back) -> Option<u64> {
    let mut bytes = 0;
    for i in (b.first..=b.last).rev() {
        bytes += wire::num::len64(&kept.get(&i)?.2);
        if i != b.last && bytes > BACK_MOST {
            return Some(i + 1);
        }
    }
    Some(b.first)
}

/// Where a feed's piece in `kept` ends: up from its first with no index
/// missing, at the last entry before one more would pass [`BACK_MOST`];
/// `end` while `kept` cannot say.
fn bottom(kept: &BTreeMap<u64, Kept>, end: u64) -> u64 {
    let (mut bytes, mut next) = (0, None);
    for (&i, e) in kept {
        if next.is_some_and(|n| n != i) {
            return end;
        }
        bytes += wire::num::len64(&e.2);
        if next.is_some() && bytes > BACK_MOST {
            return i - 1;
        }
        next = Some(i + 1);
    }
    end
}

/// A read's answer from `first` on, to the first index missing.
fn read_of(kept: BTreeMap<u64, Kept>, first: u64) -> BackRead {
    let (mut entries, mut chains) = (Vec::new(), Vec::new());
    for (n, (i, (term, chain, batch))) in (first..).zip(kept) {
        if i != n {
            break;
        }
        entries.push((i, term, batch));
        chains.push(chain);
    }
    BackRead { first, entries, chains }
}

/// The entry a row holds, by its index, when that is in `of`. A member
/// change's has no bytes (spec/HEAL.md 2.4) and takes its index as any other
/// does: a read that left it out would never go past it.
fn entry(body: RowBody, chain: u64, of: RangeInclusive<u64>) -> Option<(u64, Kept)> {
    let (index, term, batch) = match body {
        RowBody::Entry { index, term, batch } => (index, term, batch),
        RowBody::Member { index, term, .. } => (index, term, Vec::new()),
        RowBody::Hard { .. } | RowBody::Cut { .. } => return None,
    };
    of.contains(&index).then_some((index, (term, chain, batch)))
}
