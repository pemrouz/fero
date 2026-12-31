//! The journal reader (spec/SHELL.md 2.5): it answers a reopen's restore
//! (`NodeOut.restores`, SHELL 2.6).
//!
//! It holds, after boot, the segments boot read (their folders read only,
//! each to where boot found its rows end), and lists this life's folder for
//! its own segments when it reads. A restore is every row from the
//! journal's first to the chain number Node asks, given once the durable
//! mark has reached it: as boot read them, then this life's own, in tape
//! kind 6's pieces, the last marked. Node takes the rows of the resource it
//! restores and passes over the rest. Each entry's batch is checked under
//! its own checksum, as boot checks it: a row head's checksum does not
//! cover the batch, and this life's own segments were never read before
//! (SHELL 2.5).
//!
//! A restore under `group` (SHELL 2.15) names its group, and its last is
//! how many rows the group wrote in this life, which for a thread that
//! holds one group is the thread's own number of its last row
//! (spec/SHELL.md 2.15): the reader gives only the group's rows, the
//! lives' before and that many of this life's, in pieces that tile chain
//! numbers from the journal's first row read to the last of them. And it
//! takes every restore asked before a pass into that one pass, each
//! segment read once ([`JournalReader::restores`]). The reader's thread,
//! asked for one group's restore, waits [`PAIR_NS`] at most for the
//! resource's other group's, which its other thread asks a moment later,
//! so a start reads the journal once and not once a group; every other ask
//! is answered meanwhile.
//!
//! It answers Raft's read-backs too (SHELL 2.2) ([`JournalReader::back`]):
//! a group's entries from a first index to a last, read as boot reads, the
//! top part of the range given. And a piece of a group's log for a reader
//! below `flow`'s ring ([`JournalReader::log`]). For both it looks each
//! segment over once, the newest as it grows, and keeps by group what is
//! there: the lowest and highest index, the last cut, and a place to read
//! on from in every [`STEP`] bytes of the group's batches. So a read opens
//! only the segments that can touch its range and starts near its first
//! entry, and a reader far behind reads the log once and not once a piece.
//! It runs on a thread of its own ([`ReaderThread`]), so a read holds up
//! neither the kernel thread nor a flush.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io;
use std::ops::RangeInclusive;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender, TryRecvError};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use kernel::flow::Ask;
use kernel::{Back, Feed, Restore, Row, RowBody};
use wire::journal::Row as WireRow;
use wire::rows::Body;
use wire::tape::Group;
use wire::Reader;

use crate::boot::{pieces, whole, Booted, Piece, Span};
use crate::clock;
use crate::dir::{chain_of, Files, Retired};
use crate::port::{Bell, PortIn, PortOut, Taker, Weigh};
use crate::segment::HEAD;
use crate::Refused;

/// The most bytes of batches a read-back's answer gives: the top part of
/// its range, at least one entry (SHELL 2.2), as the world's disk gives.
pub const BACK_MOST: u64 = 1 << 20;

/// How long a group's restore waits for its resource's other group's, in
/// nanoseconds: 50 ms at most, and no longer than the other takes to come.
/// Two threads of one open ask within a flush of each other; one that never
/// asks is a group that wrote nothing in a life that began on no journal.
pub const PAIR_NS: u64 = 50_000_000;

/// How long the reader remembers that a group's restore went without its
/// resource's other group's, whose own then goes at once: 1 s, far past two
/// asks of one open, so a reopen long after waits for its pair again.
const APART_NS: u64 = 1_000_000_000;

/// A segment the reader reads: a retired one by its folder, or one of this
/// life's, by its name; its first chain number, and its last when a later
/// segment names the end.
#[derive(Clone, Debug)]
struct Seg {
    folder: Option<usize>,
    name: String,
    first: u64,
    last: Option<u64>,
}

impl Seg {
    /// The last chain number of it to read under `mark`.
    fn to(&self, mark: u64) -> u64 {
        self.last.map_or(mark, |l| l.min(mark))
    }

    /// Its first row's place.
    const fn start(&self) -> Place {
        (HEAD, self.first)
    }
}

/// A place in a segment to read on from: a row's first byte and its chain
/// number.
type Place = (u64, u64);

/// How many bytes of a group's entries lie between two places kept for it:
/// a piece of [`BACK_MOST`] reads a quarter more than it gives, and a
/// segment keeps few places whatever its groups.
pub const STEP: u64 = 1 << 18;

/// A read of a segment's file at a byte.
type ReadAt<'a> = Box<dyn Fn(u64, &mut [u8]) -> io::Result<usize> + 'a>;

/// How much of a segment's file a read takes at once.
const CHUNK: usize = 1 << 20;

/// What a segment holds, as far as it was looked over.
#[derive(Debug)]
struct Known {
    /// Where the rest starts.
    rest: Place,
    held: BTreeMap<([u8; 16], u16), Held>,
}

/// What a segment holds of a group.
#[derive(Debug)]
struct Held {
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

impl Held {
    /// A group's first row in a segment, of `span`.
    const fn from(span: (u64, u64)) -> Held {
        Held { span, cut: 0, gone: u64::MAX, places: Vec::new(), since: STEP }
    }

    /// The place to read the entry at `index` from, and those `back` places
    /// before it; `None` for the segment's start.
    fn place(&self, index: u64, back: usize) -> Option<(u64, Place)> {
        let past = self.places.partition_point(|p| p.0 <= index);
        self.places.get(past.checked_sub(1 + back)?).copied()
    }
}

impl Known {
    /// Takes in the row at byte `at`.
    fn see(&mut self, row: &WireRow<'_>, at: u64) {
        let span = match row.any_body() {
            Some(Body::Entry(e)) => (e.index, e.index),
            Some(Body::Member { index, .. }) => (index, index),
            Some(Body::Cut { index, .. }) => (index + 1, u64::MAX),
            _ => return,
        };
        let h = self.held.entry(key_of(row.group)).or_insert_with(|| Held::from(span));
        h.span = (h.span.0.min(span.0), h.span.1.max(span.1));
        if span.1 == u64::MAX {
            h.places.retain(|p| p.0 < span.0);
            (h.cut, h.gone, h.since) = (row.chain, h.gone.min(span.0), STEP);
            return;
        }
        if h.since >= STEP {
            h.places.push((span.0, (at, row.chain)));
            h.since = 0;
        }
        h.since += wire::num::len64(row.body);
    }
}

/// An entry as a read of the log keeps it by its index: its term, its row's
/// chain number and its batch.
type Kept = (u64, u64, Vec<u8>);

/// A group as the index keys it.
const fn key_of(g: Group) -> ([u8; 16], u16) {
    (g.resource, g.group)
}

/// A read-back's answer: the entries from `first` to the read-back's last,
/// each its index, its term and its batch, and the chain number of each
/// one's row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackRead {
    /// The first entry's index.
    pub first: u64,
    /// Each entry: its index, its term and its batch.
    pub entries: Vec<(u64, u64, Vec<u8>)>,
    /// Each entry's row, by its chain number.
    pub chains: Vec<u64>,
}

/// The journal reader of one life.
#[derive(Debug)]
pub struct JournalReader {
    retired: Vec<Retired>,
    spans: Vec<Span>,
    files: Files,
    /// This life's first chain number.
    next: u64,
    /// A piece's cap, in bytes of bodies.
    piece: u64,
    /// What each segment looked over holds: by its folder (none for this
    /// life's) and name.
    known: BTreeMap<(Option<usize>, String), Known>,
    /// The segments' files opened: a view for tests.
    opened: Cell<u64>,
    /// The segments restore passes read: a view for tests.
    passed: u64,
}

/// One restore of a pass, as its rows come in chain order.
#[derive(Debug)]
struct Want<'a> {
    r: &'a Restore,
    rows: Vec<Row>,
    /// Under `group`: this life's rows of the group taken, and the chain
    /// number of the last, once as many are taken as the restore names.
    count: u64,
    to: Option<u64>,
}

impl Want<'_> {
    /// Takes `row` if the restore reads it; `next` is the life's first
    /// chain number.
    fn see(&mut self, row: &Row, next: u64) {
        match self.r.group {
            None => {
                if row.chain <= self.r.last {
                    self.rows.push(row.clone());
                }
            }
            Some(g) => {
                if row.group != (Group { resource: self.r.resource, group: g }) {
                    return;
                }
                if row.chain < next {
                    self.rows.push(row.clone());
                } else if self.count < self.r.last {
                    self.count += 1;
                    self.rows.push(row.clone());
                    if self.count == self.r.last {
                        self.to = Some(row.chain);
                    }
                }
            }
        }
    }

    /// Whether the restore needs no row past chain `read`, every row to
    /// it read; `next` is the life's first chain number.
    fn done(&self, read: u64, next: u64) -> bool {
        match self.r.group {
            None => read >= self.r.last,
            Some(_) if self.r.last == 0 => read + 1 >= next,
            Some(_) => self.count == self.r.last,
        }
    }
}

impl JournalReader {
    /// The reader of this life: the folders boot read, what it read there,
    /// this life's folder, and the pieces' cap.
    #[must_use]
    pub fn new(retired: Vec<Retired>, booted: &Booted, files: Files, piece: u64) -> JournalReader {
        JournalReader {
            retired,
            spans: booted.spans.clone(),
            files,
            next: booted.start.next,
            piece,
            known: BTreeMap::new(),
            opened: Cell::new(0),
            passed: 0,
        }
    }

    /// Answers a restore, given the durable mark `mark`: every row up to
    /// `r.last`, in pieces; under `group`, the group's rows to the thread's
    /// own row `r.last` (the module's page).
    ///
    /// # Panics
    /// A restore past the mark is the caller's fault, and so is one under
    /// `group` of no row at all.
    ///
    /// # Errors
    /// The disk's error; `InvalidData` when a row the mark covers does not
    /// read, or its batch fails its checksum, or under `group` when the
    /// thread's own last row is not in the journal under the mark.
    pub fn restore(&self, r: &Restore, mark: u64) -> io::Result<Vec<Piece>> {
        self.pass(&[(r, mark)]).pop().unwrap_or_else(|| Err(io::Error::from(io::ErrorKind::InvalidData)))
    }

    /// Answers every restore of `asks`, each with the durable mark when it
    /// was asked, in one pass over the journal: each segment read once,
    /// as far as the restores need (spec/SHELL.md 2.15). The answers, in
    /// the order asked.
    ///
    /// # Panics
    /// As [`JournalReader::restore`]'s.
    pub fn restores(&mut self, asks: &[(Restore, u64)]) -> Vec<io::Result<Vec<Piece>>> {
        let asks: Vec<(&Restore, u64)> = asks.iter().map(|(r, m)| (r, *m)).collect();
        let before = self.opened();
        let out = self.pass(&asks);
        self.passed += self.opened() - before;
        out
    }

    /// The segments restore passes read since the reader began: a view
    /// for tests.
    #[must_use]
    pub fn passed(&self) -> u64 {
        self.passed
    }

    /// One pass for `asks`: each restore's answer.
    fn pass(&self, asks: &[(&Restore, u64)]) -> Vec<io::Result<Vec<Piece>>> {
        let mut wants: Vec<Want<'_>> = Vec::with_capacity(asks.len());
        let mut top = 0;
        for &(r, mark) in asks {
            assert!(
                r.last <= mark || r.group.is_some(),
                "io: a restore to chain {} past the durable mark {mark} is the caller's fault (spec/SHELL.md 2.5)",
                r.last
            );
            // A group's restore reads every row of the life before, whatever
            // the mark it is given (a thread's own mark may not have moved in
            // this life), and then to the stream's mark for this life's own.
            top = top.max(if r.group.is_some() { mark.max(self.next - 1) } else { r.last });
            wants.push(Want { r, rows: Vec::new(), count: 0, to: None });
        }
        let first = self.spans.first().map_or(self.next, |s| s.first);
        let failed = self.read_to(top, &mut wants).err();
        wants
            .into_iter()
            .zip(asks)
            .map(|(w, &(r, mark))| match &failed {
                Some(e) => Err(io::Error::new(e.kind(), e.to_string())),
                None => self.answer(w, r, mark, first),
            })
            .collect()
    }

    /// Reads the journal's rows in chain order up to chain `top`, boot's
    /// segments then this life's, each segment once, until every restore
    /// of `wants` is done; each row seen by each.
    fn read_to(&self, top: u64, wants: &mut [Want<'_>]) -> io::Result<()> {
        for seg in self.segments(top)? {
            if wants.iter().all(|w| w.done(seg.first - 1, self.next)) {
                break;
            }
            self.walk(&seg, seg.start(), seg.to(top), &mut |row, _| {
                let row = owned(row)?;
                wants.iter_mut().for_each(|w| w.see(&row, self.next));
                Ok(true)
            })?;
        }
        Ok(())
    }

    /// One restore's answer from its rows: kind 6's pieces, checked whole;
    /// `first` is the journal's first chain number read.
    fn answer(&self, w: Want<'_>, r: &Restore, mark: u64, first: u64) -> io::Result<Vec<Piece>> {
        let Some(g) = r.group else {
            let start = w.rows.first().map_or(1, |row: &Row| row.chain);
            let whole = (start..).zip(&w.rows).all(|(c, row)| row.chain == c)
                && w.rows.last().is_none_or(|l| l.chain == r.last);
            if !whole {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("the journal's rows up to chain {} do not read whole", r.last),
                ));
            }
            return Ok(pieces(w.rows, self.piece));
        };
        let to = match w.to {
            Some(to) => to,
            None if r.last == 0 => self.next - 1,
            None => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("group {g}'s own row {} is not in the journal under chain {mark}", r.last),
                ))
            }
        };
        assert!(first <= to, "io: a restore under group of no row at all is the caller's fault (spec/SHELL.md 2.15)");
        Ok(spread(w.rows, self.piece, first, to))
    }

    /// Answers a read-back, given the durable mark `mark`: the group's
    /// entries from `b.first` to `b.last` as the journal holds them (each
    /// index's last row, cuts applied), the top part of them, whole
    /// entries that end at `b.last`, at most [`BACK_MOST`] bytes of
    /// batches and at least one entry. `None` when an index it reaches, down
    /// from the last, is not in the journal up to the mark.
    ///
    /// The segments are read from the newest back, and only until the part
    /// is whole: a voter far behind is asked for a part at a time, so a part
    /// that read its whole range would make a catch-up cost its square.
    ///
    /// # Errors
    /// The disk's error; `InvalidData` when a row does not read, or its
    /// batch fails its checksum.
    pub fn back(&mut self, b: &Back, mark: u64) -> io::Result<Option<BackRead>> {
        if b.first == 0 || b.first > b.last {
            return Ok(None);
        }
        // Each index's term, row and batch, the last row's; and the lowest
        // index a newer segment cut, from which an older one's rows are gone.
        let (mut kept, mut gone) = (BTreeMap::new(), u64::MAX);
        for seg in self.segments(mark)?.into_iter().rev() {
            self.look(&seg, mark)?;
            let Some(held) = self.held(&seg, b) else { continue };
            // From the place a part's bytes before the last entry, or, where
            // cuts left fewer there, from further back: a place at or below
            // the first entry, or the segment's start, reads all it holds.
            let mut back = 1 + usize::try_from(BACK_MOST / STEP).unwrap_or(4);
            loop {
                let near = held.place(b.last, back).filter(|p| p.0 > b.first);
                let from = near.or_else(|| held.place(b.first, 0)).map(|p| p.1);
                for (i, e) in self.entries(&seg, from, b, held, mark, u64::MAX)?.into_iter().filter(|(i, _)| *i < gone)
                {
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
            gone = gone.min(held.gone);
        }
        Ok(None)
    }

    /// A piece of a group's log for a reader below `flow`'s ring
    /// (spec/LOG.md pick 5), given the durable mark `mark`. A top part is
    /// [`JournalReader::back`]'s, below `to`. A feed's is the entries from
    /// its first (or from the feed's next, once fed) up, before `to`, at
    /// most [`BACK_MOST`] bytes and at least one, read from the oldest
    /// segment that holds them on, a segment past the piece passed by the
    /// index, so a feed does not read the whole log again for each piece.
    /// Below 1, the log holds nothing: an empty read whose first is `to`.
    /// `None` when the journal does not hold the first under the mark.
    ///
    /// # Errors
    /// As [`JournalReader::back`].
    pub fn log(&mut self, a: &LogAsk, mark: u64) -> io::Result<Option<BackRead>> {
        let f = &a.feed;
        let (first, top) = match f.ask {
            Ask::Top if f.owed => (1, true),
            Ask::From(from) => (f.next.unwrap_or(from).max(1), false),
            Ask::Top => (f.next.unwrap_or(1).max(1), false),
        };
        if f.to <= first {
            return Ok(Some(BackRead { first: f.to, entries: Vec::new(), chains: Vec::new() }));
        }
        let b = Back { group: a.group, voter: 0, first, last: f.to - 1 };
        if top {
            return self.back(&b, mark);
        }
        let (mut kept, mut end) = (BTreeMap::new(), b.last);
        for seg in self.segments(mark)? {
            let b = Back { last: end, ..b };
            self.look(&seg, mark)?;
            let Some(held) = self.held(&seg, &b) else { continue };
            kept.split_off(&held.gone);
            let from = held.place(b.first, 0).map(|p| p.1);
            kept.extend(self.entries(&seg, from, &b, held, mark, BACK_MOST)?);
            end = bottom(&kept, end);
            kept.split_off(&(end + 1));
        }
        Ok(kept.keys().next().copied().map(|first| read_of(kept, first)))
    }

    /// What a segment looked over holds of `b`'s group, if any of it is in
    /// `b`'s range.
    fn held(&self, seg: &Seg, b: &Back) -> Option<&Held> {
        let held = self.known.get(&(seg.folder, seg.name.clone()))?.held.get(&key_of(b.group))?;
        (held.span.0 <= b.last && held.span.1 >= b.first).then_some(held)
    }

    /// The entries of `b`'s group and range in a segment, by index, each
    /// the last row's, read from the place `from` on, or from its start,
    /// until past the last cut of `held` it has the range's last or more
    /// than `most` bytes of batches.
    fn entries(
        &self,
        seg: &Seg,
        from: Option<Place>,
        b: &Back,
        held: &Held,
        mark: u64,
        most: u64,
    ) -> io::Result<BTreeMap<u64, Kept>> {
        let (mut own, mut bytes) = (BTreeMap::new(), 0);
        self.walk(seg, from.unwrap_or(seg.start()), seg.to(mark), &mut |row, _| {
            if row.group != b.group {
                return Ok(true);
            }
            let mut last = false;
            match owned(row)?.body {
                RowBody::Cut { from } => {
                    own.split_off(&from);
                    bytes = own.values().map(|e: &Kept| wire::num::len64(&e.2)).sum();
                }
                body => {
                    if let Some((i, e)) = entry(body, row.chain, b.first..=b.last) {
                        bytes += wire::num::len64(&e.2);
                        last = i == b.last;
                        own.insert(i, e);
                    }
                }
            }
            Ok(row.chain < held.cut || !(last || bytes > most))
        })?;
        Ok(own)
    }

    /// Looks over what it has not yet of a segment, up to `mark`.
    fn look(&mut self, seg: &Seg, mark: u64) -> io::Result<()> {
        let key = (seg.folder, seg.name.clone());
        let mut known = self.known.remove(&key).unwrap_or(Known { rest: seg.start(), held: BTreeMap::new() });
        if known.rest.1 <= seg.to(mark) {
            let rest = known.rest;
            known.rest = self.walk(seg, rest, seg.to(mark), &mut |row, at| {
                known.see(row, at);
                Ok(true)
            })?;
        }
        self.known.insert(key, known);
        Ok(())
    }

    /// Reads a segment's rows in chain order, each whole, from a place to
    /// chain `to`, [`CHUNK`] bytes of the file at a time. `see` is given
    /// each with the byte it starts at, and says whether to go on. The
    /// place after the last row given.
    fn walk(
        &self,
        seg: &Seg,
        from: Place,
        to: u64,
        see: &mut dyn FnMut(&WireRow<'_>, u64) -> io::Result<bool>,
    ) -> io::Result<Place> {
        self.opened.set(self.opened.get() + 1);
        let (mut at, mut next) = from;
        let read: ReadAt<'_> = match seg.folder.map(|f| &self.retired[f]) {
            Some(folder) => {
                let h = folder.open(&seg.name)?;
                Box::new(move |at, buf| folder.read_at(&h, at, buf))
            }
            None => {
                let h = self.files.open_read(&seg.name)?;
                Box::new(move |at, buf| self.files.disk().read_at(&h, at, buf))
            }
        };
        let mut bytes = Vec::new();
        while next <= to {
            let had = bytes.len();
            let on = at + wire::num::len64(&bytes);
            bytes.resize(had + CHUNK, 0);
            let n = read(on, &mut bytes[had..])?;
            bytes.truncate(had + n);
            let end = at + wire::num::len64(&bytes);
            let mut r = Reader::new(&bytes);
            while next <= to {
                let start = end - r.left();
                match r.log_row() {
                    Ok(row) if row.chain == next && whole(&row) => {
                        next += 1;
                        if !see(&row, start)? {
                            return Ok((end - r.left(), next));
                        }
                    }
                    _ if n == 0 => {
                        return Err(io::Error::new(io::ErrorKind::InvalidData, format!("chain {next} does not read")))
                    }
                    _ => break,
                }
            }
            let left = r.left();
            at = end - left;
            bytes.drain(..bytes.len() - usize::try_from(left).unwrap_or(0));
        }
        Ok((at, next))
    }

    /// The segments a read-back opened since the reader began: a view for
    /// tests.
    #[must_use]
    pub fn opened(&self) -> u64 {
        self.opened.get()
    }

    /// Every segment whose rows start at or under `mark`, in chain order:
    /// boot's, then this life's.
    fn segments(&self, mark: u64) -> io::Result<Vec<Seg>> {
        let mut out: Vec<Seg> = self
            .spans
            .iter()
            .filter(|s| s.first <= mark)
            .map(|s| Seg { folder: Some(s.folder), name: s.name.clone(), first: s.first, last: Some(s.last) })
            .collect();
        if mark >= self.next {
            let mut own: Vec<(u64, String)> = self
                .files
                .list()?
                .into_iter()
                .filter_map(|n| chain_of(&n, self.files.epoch()).map(|c| (c, n)))
                .collect();
            own.sort_unstable();
            for (k, (n, name)) in own.iter().enumerate() {
                if *n > mark {
                    break;
                }
                let last = own.get(k + 1).map(|(m, _)| m - 1);
                out.push(Seg { folder: None, name: name.clone(), first: *n, last });
            }
        }
        Ok(out)
    }
}

/// A group's rows in kind 6's pieces under `group` (spec/SHELL.md 2.15):
/// at most `cap` bytes of bodies a piece, one row at least; the pieces
/// tile the chain numbers from `first` to `to`, each from one past the
/// last one's end and to its last row, the last piece to `to`, marked the
/// end. No row: one piece of none.
#[must_use]
pub fn spread(rows: Vec<Row>, cap: u64, first: u64, to: u64) -> Vec<Piece> {
    let mut out = pieces(rows, cap);
    let mut from = first;
    for p in &mut out {
        p.first = from;
        from = p.last + 1;
    }
    match out.last_mut() {
        Some(p) => p.last = to,
        None => out.push(Piece { first, last: to, end: true, rows: Vec::new() }),
    }
    out
}

/// What the kernel thread asks the reader's thread, each with the durable
/// mark when it asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReadAsk {
    /// A reopen's restore (or an open's).
    Restore(Restore, u64),
    /// A read-back.
    Back(Back, u64),
    /// A piece of a group's log for a reader (spec/LOG.md pick 5).
    Log(LogAsk, u64),
}

/// A reader's feed, as Node held it at the ask, and its group by the
/// resource's id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LogAsk {
    /// The feed.
    pub feed: Feed,
    /// Its group.
    pub group: Group,
}

impl Weigh for ReadAsk {
    fn weight(&self) -> usize {
        64
    }
}

/// What the reader's thread gives back.
#[derive(Debug)]
pub enum ReadAnswer {
    /// A restore's rows, in kind 6's pieces.
    Restore(Restore, Vec<Piece>),
    /// A read-back's entries.
    Back(Back, BackRead),
    /// A piece of a group's log, or none held under the mark.
    Log(LogAsk, Option<BackRead>),
    /// A read the journal could not answer: the process must stop, since
    /// a restore or a read-back left unanswered holds its copy for ever.
    /// It stops as `journal-unreadable` (132, SHELL 2.14).
    Failed(Refused),
}

/// A kernel thread's restores asked of the reader and not yet given to
/// Node, in the order Node asked them. Node gives a piece's rows to the
/// restore it asked first, and the reader lets a later ask overtake a
/// restore that waits for its pair, so an answer is held here until every
/// one before it has come (spec/SHELL.md 2.15).
#[derive(Debug, Default)]
pub struct Asked {
    waiting: VecDeque<(Restore, Option<Vec<Piece>>)>,
}

impl Asked {
    /// Node's next restore, asked of the reader.
    pub fn ask(&mut self, r: &Restore) {
        self.waiting.push_back((r.clone(), None));
    }

    /// The answer to restore `r`, and the pieces Node may have now: its own
    /// and those that waited behind it, once none before it waits.
    ///
    /// # Panics
    /// An answer to a restore not asked, the caller's fault.
    pub fn answer(&mut self, r: &Restore, pieces: Vec<Piece>) -> Vec<Piece> {
        let asked = self.waiting.iter_mut().find(|(ask, got)| got.is_none() && ask == r);
        asked.expect("io: an answer to a restore not asked (spec/SHELL.md 2.15)").1 = Some(pieces);
        let mut out = Vec::new();
        while self.waiting.front().is_some_and(|(_, got)| got.is_some()) {
            out.extend(self.waiting.pop_front().and_then(|(_, got)| got).unwrap_or_default());
        }
        out
    }
}

/// The asks the reader's thread takes at once; the rest wait in the
/// kernel thread's outbox.
pub const ASKS: usize = 64;

/// The journal reader on a thread of its own (SHELL 2.2): it takes asks
/// from a bounded queue, parks when there is none, and gives each answer
/// on a queue with no bound, ringing the kernel thread's bell.
#[derive(Debug)]
pub struct ReaderThread {
    tx: Option<SyncSender<ReadAsk>>,
    answers: Option<Receiver<ReadAnswer>>,
    /// Each kernel thread's own queues under a thread a group, told to
    /// the reader's thread as the thread is made ([`ReaderThread::join`]).
    joins: Option<Sender<Joined>>,
    stop: Arc<AtomicBool>,
    /// The segments its restore passes read so far.
    passed: Arc<AtomicU64>,
    thread: Option<JoinHandle<()>>,
}

impl ReaderThread {
    /// Starts the reader's thread on `reader`, its answers told by `bell`.
    ///
    /// # Errors
    /// The system's error when the thread cannot start.
    pub fn start(reader: JournalReader, bell: Bell) -> io::Result<ReaderThread> {
        let (tx, rx) = mpsc::sync_channel(ASKS);
        let (atx, answers) = mpsc::channel();
        let (jtx, joins) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let passed = Arc::new(AtomicU64::new(0));
        let (st, pa) = (Arc::clone(&stop), Arc::clone(&passed));
        let thread = thread::Builder::new()
            .name("fero-reader".into())
            .spawn(move || serve(reader, (rx, atx, bell), &joins, &st, &pa))?;
        Ok(ReaderThread { tx: Some(tx), answers: Some(answers), joins: Some(jtx), stop, passed, thread: Some(thread) })
    }

    /// The segments the restore passes read since the thread began
    /// ([`JournalReader::passed`]): a view for tests.
    #[must_use]
    pub fn passed(&self) -> u64 {
        self.passed.load(Ordering::Acquire)
    }

    /// Kernel thread's own ends under a thread a group (spec/SHELL.md
    /// 2.15): a queue of its asks, with an outbox of `cap` bytes, and a
    /// queue of their answers, each rung on `bell`. The reader takes every
    /// thread's asks queued when it wakes into one pass. None once the
    /// reader stopped.
    pub fn join(&self, cap: usize, bell: Bell) -> Option<(PortOut<ReadAsk>, PortIn<ReadAnswer>)> {
        let t = self.thread.as_ref()?;
        let (tx, rx) = mpsc::sync_channel(ASKS);
        let (atx, answers) = mpsc::channel();
        self.joins.as_ref()?.send((rx, atx, bell)).ok()?;
        t.thread().unpark();
        Some((PortOut::new(tx, cap, Some(Taker::Park(t.thread().clone()))), PortIn::new(answers)))
    }

    /// The kernel thread's end of the asks, with an outbox of `cap` bytes;
    /// taken once.
    pub fn port(&mut self, cap: usize) -> Option<PortOut<ReadAsk>> {
        let tx = self.tx.take()?;
        let taker = self.thread.as_ref().map(|t| Taker::Park(t.thread().clone()));
        Some(PortOut::new(tx, cap, taker))
    }

    /// The kernel thread's end of the answers; taken once.
    pub fn answers(&mut self) -> Option<PortIn<ReadAnswer>> {
        self.answers.take().map(PortIn::new)
    }

    /// Stops the thread, as a drop does; a read under way ends first.
    pub fn stop(self) {}
}

impl Drop for ReaderThread {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.tx = None;
        self.joins = None;
        crate::port::finish(self.thread.take());
    }
}

/// A kernel thread's queues: its asks, where their answers go, and its
/// bell.
type Joined = (Receiver<ReadAsk>, Sender<ReadAnswer>, Bell);

/// An ask not yet answered: whose queue it came on, and, for a restore whose
/// resource's other group's is not asked, until when it waits.
#[derive(Debug)]
struct Waiting {
    ask: ReadAsk,
    from: usize,
    until: u64,
}

/// The group a restore asks, when it names one: its resource and number.
fn group_of(ask: &ReadAsk) -> Option<([u8; 16], u16)> {
    match ask {
        ReadAsk::Restore(Restore { resource, group: Some(g), .. }, _) => Some((*resource, *g)),
        _ => None,
    }
}

/// Which asks go now and which wait (spec/SHELL.md 2.15).
#[derive(Debug, Default)]
struct Pairs {
    /// The groups whose resource's other group's restore went without
    /// theirs, which goes at once when it comes; each until when.
    apart: BTreeMap<([u8; 16], u16), u64>,
}

impl Pairs {
    /// Takes out of `asks` those that go at `now`, in the order they came:
    /// every one but a group's restore whose resource's other group's is not
    /// asked, did not go without it, and may still come in time.
    fn due(&mut self, asks: &mut Vec<Waiting>, now: u64) -> Vec<Waiting> {
        self.apart.retain(|_, until| *until > now);
        let asked: BTreeSet<([u8; 16], u16)> = asks.iter().filter_map(|w| group_of(&w.ask)).collect();
        // The other group of each restore that comes alone.
        let lone = |w: &Waiting| {
            let (resource, g) = group_of(&w.ask).filter(|own| !self.apart.contains_key(own))?;
            let other = (resource, 1 - g.min(1));
            (!asked.contains(&other)).then_some(other)
        };
        let (wait, due): (Vec<Waiting>, Vec<Waiting>) =
            std::mem::take(asks).into_iter().partition(|w| w.until > now && lone(w).is_some());
        let without: Vec<([u8; 16], u16)> = due.iter().filter_map(lone).collect();
        for w in &due {
            if let Some(own) = group_of(&w.ask) {
                self.apart.remove(&own);
            }
        }
        self.apart.extend(without.into_iter().map(|other| (other, now.saturating_add(APART_NS))));
        *asks = wait;
        due
    }
}

/// The reader's thread: every ask queued when it wakes taken at once, each
/// kernel thread's, the restores among them read in one pass
/// (spec/SHELL.md 2.15), and each answered on its thread's queue. A
/// group's restore first waits [`PAIR_NS`] at most for its resource's
/// other group's, and holds up no other ask ([`Pairs`]), so a later one of
/// its thread's may be answered first; [`Asked`] puts them back in order.
fn serve(mut reader: JournalReader, first: Joined, joins: &Receiver<Joined>, stop: &AtomicBool, passed: &AtomicU64) {
    let mut queues = vec![first];
    let mut asks = Vec::new();
    let mut pairs = Pairs::default();
    loop {
        if stop.load(Ordering::Acquire) {
            return;
        }
        while let Ok(j) = joins.try_recv() {
            queues.push(j);
        }
        let mut gone = 0;
        let now = clock::steady_ns();
        for (from, (rx, _, _)) in queues.iter().enumerate() {
            loop {
                match rx.try_recv() {
                    Ok(ask) => asks.push(Waiting { ask, from, until: now.saturating_add(PAIR_NS) }),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        gone += 1;
                        break;
                    }
                }
            }
        }
        let due = pairs.due(&mut asks, now);
        if due.is_empty() {
            match asks.iter().map(|w| w.until).min() {
                Some(end) => thread::park_timeout(Duration::from_nanos(end.saturating_sub(clock::steady_ns()))),
                None if gone == queues.len() => return,
                None => thread::park(),
            }
            continue;
        }
        let (due, from): (Vec<ReadAsk>, Vec<usize>) = due.into_iter().map(|w| (w.ask, w.from)).unzip();
        let answers = answer_all(&mut reader, due);
        passed.store(reader.passed(), Ordering::Release);
        for (answer, i) in answers.into_iter().zip(from) {
            let (_, tx, bell) = &queues[i];
            if tx.send(answer).is_ok() {
                bell.ring();
            }
        }
    }
}

/// The answers to `asks`, in the order asked: its restores read in one
/// pass ([`JournalReader::restores`]), its read-backs each as now.
pub fn answer_all(reader: &mut JournalReader, asks: Vec<ReadAsk>) -> Vec<ReadAnswer> {
    let restores: Vec<(Restore, u64)> = asks
        .iter()
        .filter_map(|a| match a {
            ReadAsk::Restore(r, mark) => Some((r.clone(), *mark)),
            ReadAsk::Back(..) | ReadAsk::Log(..) => None,
        })
        .collect();
    let mut restored = if restores.is_empty() { Vec::new() } else { reader.restores(&restores) }.into_iter();
    let mut out = Vec::with_capacity(asks.len());
    for ask in asks {
        out.push(match ask {
            ReadAsk::Restore(r, _) => match restored.next() {
                Some(Ok(pieces)) => ReadAnswer::Restore(r, pieces),
                Some(Err(e)) => ReadAnswer::Failed(Refused::journal_unreadable(format!(
                    "the journal could not be read for a restore to row {}: {e}",
                    r.last
                ))),
                None => ReadAnswer::Failed(Refused::journal_unreadable("a restore went unanswered".into())),
            },
            ReadAsk::Back(b, mark) => match reader.back(&b, mark) {
                Ok(Some(read)) => ReadAnswer::Back(b, read),
                Ok(None) => ReadAnswer::Failed(Refused::journal_unreadable(format!(
                    "the journal does not hold group {}'s entries {} to {} under chain {mark}",
                    b.group.group, b.first, b.last
                ))),
                Err(e) => ReadAnswer::Failed(Refused::journal_unreadable(format!(
                    "the journal could not be read for a read-back: {e}"
                ))),
            },
            ReadAsk::Log(a, mark) => match reader.log(&a, mark) {
                Ok(read) => ReadAnswer::Log(a, read),
                Err(e) => ReadAnswer::Failed(Refused::journal_unreadable(format!(
                    "the journal could not be read for a reader of the log: {e}"
                ))),
            },
        });
    }
    out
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

/// A journal row out of the bytes it was read from.
fn owned(row: &WireRow<'_>) -> io::Result<Row> {
    Row::of(row).ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))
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

#[cfg(test)]
mod tests {
    use super::*;

    const S: u64 = 1_000_000_000;

    /// A restore of group `g` of resource `r`, and a read-back, each asked
    /// at `at`.
    fn restore(r: u8, g: u16, at: u64) -> Waiting {
        let restore = Restore { resource: [r; 16], group: Some(g), last: 1 };
        Waiting { ask: ReadAsk::Restore(restore, 1), from: 0, until: at + PAIR_NS }
    }

    fn back(at: u64) -> Waiting {
        let back = Back { group: Group { resource: [9; 16], group: 0 }, voter: 1, first: 1, last: 2 };
        Waiting { ask: ReadAsk::Back(back, 1), from: 0, until: at + PAIR_NS }
    }

    /// What goes at `now` of those waiting and `more`: each restore's
    /// resource and group, and 9 for the read-back.
    fn go(p: &mut Pairs, waiting: &mut Vec<Waiting>, more: Vec<Waiting>, now: u64) -> Vec<(u8, u16)> {
        waiting.extend(more);
        p.due(waiting, now).iter().map(|w| group_of(&w.ask).map_or((9, 0), |(r, g)| (r[0], g))).collect()
    }

    /// A lone restore waits for its pair and holds up nothing else: a
    /// read-back and another resource's pair go at once, and each lone one
    /// has an end of its own.
    #[test]
    fn a_lone_restore_waits_and_every_other_ask_goes() {
        let (mut p, mut w) = (Pairs::default(), Vec::new());
        assert_eq!(go(&mut p, &mut w, vec![restore(1, 0, S)], S), []);
        let more = vec![back(S), restore(2, 1, S), restore(2, 0, S)];
        assert_eq!(go(&mut p, &mut w, more, S), [(9, 0), (2, 1), (2, 0)]);
        // A second lone one, 40 ms later, waits its own 50 ms.
        let later = S + 40_000_000;
        assert_eq!(go(&mut p, &mut w, vec![restore(3, 1, later)], later), []);
        assert_eq!(go(&mut p, &mut w, vec![], S + PAIR_NS), [(1, 0)], "the first one's time is out");
        assert_eq!(go(&mut p, &mut w, vec![restore(3, 0, S + PAIR_NS)], S + PAIR_NS), [(3, 1), (3, 0)], "one pass");
        assert!(w.is_empty());
    }

    /// A restore whose other group's went without it does not wait; long
    /// after, or once a pair was served, it does.
    #[test]
    fn a_restore_left_behind_goes_at_once_and_only_then() {
        let (mut p, mut w) = (Pairs::default(), Vec::new());
        assert_eq!(go(&mut p, &mut w, vec![restore(1, 0, S)], S + PAIR_NS), [(1, 0)]);
        let soon = S + 2 * PAIR_NS;
        assert_eq!(go(&mut p, &mut w, vec![restore(1, 1, soon)], soon), [(1, 1)], "left behind");
        assert_eq!(go(&mut p, &mut w, vec![restore(1, 1, soon)], soon), [], "that was its one time");
        assert_eq!(go(&mut p, &mut w, vec![], soon + PAIR_NS), [(1, 1)]);
        // A pair served takes the note away.
        let pair = vec![restore(1, 0, soon + PAIR_NS), restore(1, 1, soon + PAIR_NS)];
        assert_eq!(go(&mut p, &mut w, pair, soon + PAIR_NS).len(), 2);
        assert_eq!(go(&mut p, &mut w, vec![restore(1, 0, 3 * S)], 3 * S), []);
        // And so does a second.
        assert_eq!(go(&mut p, &mut w, vec![], 3 * S + PAIR_NS), [(1, 0)]);
        let long = 5 * S;
        assert_eq!(go(&mut p, &mut w, vec![restore(1, 1, long)], long), []);
    }

    /// Whatever order the answers come in, a thread steps its restores in
    /// the order it asked them, each once and whole.
    #[test]
    fn a_thread_s_restores_are_stepped_in_the_order_asked() {
        let of = |r: u8| Restore { resource: [r; 16], group: Some(0), last: 1 };
        // Two pieces each, named by their first row.
        let two = |r: u64| [(10 * r, false), (10 * r + 1, true)];
        let pieces = |r: u64| {
            two(r).map(|(n, end)| Piece { first: n, last: n, end, rows: Vec::new() }).into_iter().collect::<Vec<_>>()
        };
        let firsts = |p: Vec<Piece>| p.iter().map(|p| (p.first, p.end)).collect::<Vec<_>>();
        let mut asked = Asked::default();
        // The first resource twice, as one closed and opened again asks.
        for r in [1, 2, 3, 1] {
            asked.ask(&of(r));
        }
        assert_eq!(firsts(asked.answer(&of(2), pieces(2))), [], "the first has not come");
        assert_eq!(firsts(asked.answer(&of(1), pieces(1))), [two(1), two(2)].concat());
        assert_eq!(firsts(asked.answer(&of(1), pieces(4))), [], "the third has not come");
        assert_eq!(firsts(asked.answer(&of(3), pieces(3))), [two(3), two(4)].concat());
        asked.ask(&of(5));
        assert_eq!(firsts(asked.answer(&of(5), pieces(5))), two(5));
    }
}
