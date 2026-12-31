//! The journal reader (spec/SHELL.md 2.5, spec/DISK.md 2.3): it answers
//! a reopen's restore (`NodeOut.restores`, SHELL 2.6) and Raft's
//! read-backs (SHELL 2.2), from the tables this start took.
//!
//! A table's rows are in files, in the order they are read
//! ([`Takes::files`]): those of the ranges each group's `start` names, then
//! this start's own from where its lines begin to the durable mark. Every
//! row is checked under its checksum as the take checks it.
//!
//! A restore names its resource, which names its table. Its rows are those
//! the take read, given once, to the first restore of each group; a later
//! restore (a table closed and opened again) reads every file again. The
//! pieces (tape kind 6) number the rows from 1 in the order read (DISK 2.3
//! step 5): both groups under `one`, the group a restore names under
//! `group` (SHELL 2.15). A restore of a table whose take still runs waits and holds up no
//! other ask. Under `group` a group's restore waits [`PAIR_NS`] at most
//! for its resource's other group's, which its other thread asks a moment
//! later, so a reopen reads the table's lines once and not once a group
//! (SHELL 2.3).
//!
//! A read-back gives the top part of its range, each entry's last row, cuts
//! applied. So does a read of the log for a reader below `flow`'s ring
//! (spec/LOG.md pick 5), or the entries from an index up. Each opens the
//! files that can hold its part alone, since a file that grows no more keeps
//! the span of indexes it was read to hold ([`Span`]). The reader runs on a
//! thread of its own ([`ReaderThread`]), so a read holds up neither the
//! kernel thread nor a flush.
//!
//! An ask of a table broken or held by another server is answered once
//! every kernel thread is told so ([`Told`]), as the journal's thread tells
//! of one lost: that closes the copy that asked. A restore is then answered
//! with no piece, since each one asked must end, a read-back is short, and
//! a read of the log finds none.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io;
use std::ops::RangeInclusive;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender, TryRecvError};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use kernel::flow::Ask;
use kernel::{Back, Feed, Restore, Row, RowBody};
use wire::journal::ROW_HEAD;
use wire::tape::Group;

use crate::clock;
use crate::hold::{File, Hold, Reads, Span};
use crate::lease::Error;
use crate::port::{Bell, PortIn, PortOut, Taker, Weigh};
use crate::tables::{Table, Tables};
use crate::Refused;

/// The most bytes of batches a read-back's answer gives: the top part of
/// its range, at least one entry (SHELL 2.2), as the world's disk gives.
pub const BACK_MOST: u64 = 1 << 20;

/// One piece of a restore (tape kind 6): its first and last chain number,
/// whether it is the last, and its rows in chain order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Piece {
    /// Its first chain number.
    pub first: u64,
    /// Its last.
    pub last: u64,
    /// Whether it is the last piece.
    pub end: bool,
    /// The rows, in chain order.
    pub rows: Vec<Row>,
}

/// A read-back's answer: the entries from `first` to the read-back's last,
/// each its index, its term and its batch, and each one's row (DISK 2.3
/// step 5).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackRead {
    /// The first entry's index.
    pub first: u64,
    /// Each entry: its index, its term and its batch.
    pub entries: Vec<(u64, u64, Vec<u8>)>,
    /// Each entry's row: one of another server start by its place, from 1,
    /// among the group's the take read of others; one of this start's own by
    /// its chain number, past all of those before it.
    pub chains: Vec<u64>,
}

/// An entry as a read of the log keeps it by its index: its term, its row's
/// number ([`BackRead::chains`]), and its batch.
type Kept = (u64, u64, Vec<u8>);

/// What the reader has of the table an ask names.
enum Got<T> {
    /// Its take runs, or it is lost and not yet told so.
    Taking,
    /// This start does not hold it.
    Lost,
    /// What was read of it.
    Here(T),
}

/// A read's answer as its thread gives it: `None` while the table's take
/// runs, and nothing read of one not held here.
fn some<T>(got: Got<Option<T>>) -> Option<Option<T>> {
    match got {
        Got::Taking => None,
        Got::Lost => Some(None),
        Got::Here(read) => Some(read),
    }
}

/// A table every kernel thread is told is lost, by its name, and the
/// address of the live server that holds it, `""` for a broken one
/// (spec/DISK.md 2.3, 2.10).
pub type Told = (String, String);

/// The journal reader of one server start.
#[derive(Debug)]
pub struct JournalReader {
    tables: Arc<Tables>,
    /// A piece's cap, in bytes of bodies.
    piece: u64,
    /// Told before any answer made since goes.
    tells: RefCell<Vec<Told>>,
    /// Whether an ask waits for the journal's thread to tell a loss, which
    /// wakes no reader.
    soon: Cell<bool>,
    /// The files read-backs and reads of the log opened: a view for tests.
    opened: Cell<u64>,
}

impl JournalReader {
    /// The reader of this start's tables, with the pieces' cap.
    #[must_use]
    pub fn new(tables: Arc<Tables>, piece: u64) -> JournalReader {
        JournalReader { tables, piece, tells: RefCell::default(), soon: Cell::default(), opened: Cell::default() }
    }

    /// The files read-backs and reads of the log opened so far.
    #[must_use]
    pub fn opened(&self) -> u64 {
        self.opened.get()
    }

    /// What every kernel thread must be told before the answers made so
    /// far, each once.
    pub fn tells(&self) -> Vec<Told> {
        let mut told = self.tells.take();
        told.sort_unstable();
        told.dedup();
        told
    }

    /// Notes that every kernel thread must be told table `name` is lost, and
    /// the live server that holds it.
    fn away<T>(&self, name: &str, address: &str) -> Got<T> {
        self.tells.borrow_mut().push((name.into(), address.into()));
        Got::Lost
    }

    /// Runs `f` on resource `id`'s table, given its name, its holds and the
    /// rows its take read that no restore took, once its take, which is
    /// started here, is done.
    fn held<T>(
        &self,
        id: [u8; 16],
        f: impl FnOnce(&mut [Hold], &mut [Option<Vec<Row>>; 2]) -> io::Result<T>,
    ) -> Result<Got<(String, T)>, Refused> {
        let Some(name) = self.tables.name_of(id) else {
            let id: String = id.iter().map(|b| format!("{b:02x}")).collect();
            return Err(Refused::journal_unreadable(format!("no table this server start opened has the id {id}")));
        };
        self.tables.want(&name).map_err(|e| Refused::dir_condemned(format!("the take of the table {name}: {e}")))?;
        let got = self.tables.with(&name, |t| match t {
            Table::Taking(None) => Ok(Got::Taking),
            Table::Taking(Some(address)) => Ok(self.away(&name, address)),
            Table::Lost => Ok(Got::Lost),
            Table::Broken(_) => Ok(self.away(&name, "")),
            Table::Stopped(r) => Err(r.clone()),
            Table::Held(holds, rows, _) => Ok(Got::Here(f(holds, rows))),
        });
        Ok(match got.unwrap_or(Ok(Got::Taking))? {
            Got::Taking => Got::Taking,
            Got::Lost => Got::Lost,
            Got::Here(Ok(t)) => Got::Here((name, t)),
            Got::Here(Err(e)) => self.unread(&name, e.into()),
        })
    }

    /// What a read of `name` that failed with `why` comes to: broken, or
    /// lost, which the journal's thread then tells.
    fn unread<T>(&self, name: &str, why: Error) -> Got<T> {
        if self.tables.unread(name, why) {
            return self.away(name, "");
        }
        self.soon.set(true);
        Got::Taking
    }

    /// The rows of resource `id`'s `groups` up to chain `mark`, each
    /// group's in the order read: those its take read, once, and later its
    /// files read again, each once for both groups.
    fn rows(&self, id: [u8; 16], groups: &[u16], mark: u64) -> Result<Got<Vec<Vec<Row>>>, Refused> {
        let takes = self.tables.takes();
        let got = self.held(id, |holds, rows| {
            groups
                .iter()
                .map(|&g| usize::from(g.min(1)))
                .map(|g| match rows[g].take() {
                    Some(rows) => Ok(Ok(rows)),
                    None => Ok(Err(takes.files(&mut holds[g], mark)?.to_vec())),
                })
                .collect::<io::Result<Vec<_>>>()
        })?;
        let (name, got) = match got {
            Got::Taking => return Ok(Got::Taking),
            Got::Lost => return Ok(Got::Lost),
            Got::Here(got) => got,
        };
        if got.iter().any(Result::is_err) {
            self.tables.read_once();
        }
        let mut reads = Reads::default();
        let mut read = |g: u16, files: Vec<File>| -> Result<Vec<Row>, Error> {
            let rows = files.iter().map(|f| takes.rows(&mut reads, &f.lines, id, g));
            Ok(rows.collect::<Result<Vec<_>, _>>()?.concat())
        };
        let out = groups.iter().zip(got).map(|(&g, got)| got.or_else(|files| read(g, files)));
        Ok(match out.collect() {
            Ok(rows) => Got::Here(rows),
            Err(e) => self.unread(&name, e),
        })
    }

    /// Answers restores of one resource asked together, given each one's
    /// durable mark: its rows, both groups' under `one` and its group's
    /// under `group`, numbered from 1, in kind 6's pieces, or no piece for a
    /// table not held here; `None` while its take runs. One pass reads them
    /// all, to the highest mark: no line of a group is written before its
    /// restore.
    ///
    /// # Errors
    /// What stops the server: this start's own disk.
    pub fn restores(&self, asks: &[(&Restore, u64)]) -> Result<Option<Vec<Vec<Piece>>>, Refused> {
        let Some((first, _)) = asks.first() else { return Ok(Some(Vec::new())) };
        let groups: Vec<u16> = asks.iter().flat_map(|(r, _)| r.group.map_or(vec![0, 1], |g| vec![g])).collect();
        let mark = asks.iter().map(|(_, m)| *m).max().unwrap_or(0);
        let mut rows = match self.rows(first.resource, &groups, mark)? {
            Got::Taking => return Ok(None),
            Got::Lost => return Ok(Some(vec![Vec::new(); asks.len()])),
            Got::Here(rows) => rows,
        }
        .into_iter();
        let mut out = Vec::new();
        for (r, _) in asks {
            let mut mine: Vec<Row> = Vec::new();
            for _ in 0..r.group.map_or(2, |_| 1) {
                mine.extend(rows.next().unwrap_or_default());
            }
            for (c, row) in (1..).zip(mine.iter_mut()) {
                row.chain = c;
            }
            let n = wire::num::len64(&mine);
            out.push(spread(mine, self.piece, 1, n));
        }
        Ok(Some(out))
    }

    /// Answers a restore, given the durable mark `mark`
    /// ([`JournalReader::restores`]).
    ///
    /// # Errors
    /// As [`JournalReader::restores`].
    pub fn restore(&self, r: &Restore, mark: u64) -> Result<Option<Vec<Piece>>, Refused> {
        Ok(self.restores(&[(r, mark)])?.and_then(|mut p| p.pop()))
    }

    /// Answers a read-back, given the durable mark `mark`: the group's
    /// entries from `b.first` to `b.last` as its rows hold them (each
    /// index's last row, cuts applied), the top part of them, whole
    /// entries that end at `b.last`, at most [`BACK_MOST`] bytes of
    /// batches and at least one entry. `Ok(None)` while its take runs;
    /// `Some(None)` for a table not held here, or when an index it reaches,
    /// down from the last, is not in its rows.
    ///
    /// # Errors
    /// As [`JournalReader::restores`].
    pub fn back(&self, b: &Back, mark: u64) -> Result<Option<Option<BackRead>>, Refused> {
        self.part(b, false, mark).map(some)
    }

    /// A piece of a group's log for a reader below `flow`'s ring
    /// (spec/LOG.md pick 5), given the durable mark `mark`. A top part is
    /// [`JournalReader::back`]'s, below `to`. A feed's is the entries from
    /// its first (or from the feed's next, once fed) up, before `to`, at
    /// most [`BACK_MOST`] bytes and at least one. Below 1, the log holds
    /// nothing: an empty read whose first is `to`. `Ok(None)` while its
    /// table's take runs; `Some(None)` for a table not held here, or when
    /// its rows do not hold the first.
    ///
    /// # Errors
    /// As [`JournalReader::restores`].
    pub fn log(&self, a: &LogAsk, mark: u64) -> Result<Option<Option<BackRead>>, Refused> {
        let f = &a.feed;
        let (first, down) = match (f.owed, f.ask) {
            (true, Ask::Top) => (1, true),
            (true, Ask::From(from)) => (from.max(1), false),
            (false, _) => (f.next.unwrap_or(1).max(1), false),
        };
        if f.to <= first {
            return Ok(Some(Some(BackRead { first: f.to, entries: Vec::new(), chains: Vec::new() })));
        }
        let b = Back { group: a.group, voter: 0, first, last: f.to - 1 };
        self.part(&b, !down, mark).map(some)
    }

    /// The entries of `b`'s range as its group's rows hold them up to
    /// `mark`, each index's last row, cuts applied: the lowest of them with
    /// `up`, else the top part, at most [`BACK_MOST`] bytes and at least one
    /// entry. A top part is read from the newest file back, until it is
    /// whole; the lowest from the oldest on. A file whose span the range
    /// does not touch is passed over: the take gave its files' spans, and
    /// one of this start's own is kept once it was read and grows no more.
    fn part(&self, b: &Back, up: bool, mark: u64) -> Result<Got<Option<BackRead>>, Refused> {
        if b.first == 0 || b.first > b.last {
            return Ok(Got::Here(None));
        }
        let (takes, id, g) = (self.tables.takes(), b.group.resource, usize::from(b.group.group.min(1)));
        let (name, files) = match self.held(id, |holds, _| Ok(takes.files(&mut holds[g], mark)?.to_vec()))? {
            Got::Taking => return Ok(Got::Taking),
            Got::Lost => return Ok(Got::Lost),
            Got::Here(got) => got,
        };
        // Past what each file's rows are numbered: this start's own by their
        // chain numbers, another's by their place among those the take
        // read, each past the others before it.
        let mine = |f: &File| f.lines.word == takes.word;
        let (mut read, mut chain) = (0, 0);
        let mut past = Vec::new();
        for f in &files {
            past.push(if mine(f) { read } else { chain + read });
            if mine(f) {
                chain = f.lines.hi;
            } else {
                read += f.span.map_or(0, |s| s.rows);
            }
        }
        // The entries so far; the lowest index a newer file cut, from which
        // an older one's are gone; and the last a part may still hold.
        let (mut kept, mut gone, mut last) = (BTreeMap::new(), u64::MAX, b.last);
        for i in 0..files.len() {
            let k = if up { i } else { files.len() - 1 - i };
            let f = &files[k];
            if f.span.is_some_and(|s| s.lo > last || s.hi < b.first) {
                continue;
            }
            self.opened.set(self.opened.get() + 1);
            let mut reads = Reads::default();
            let mut of = |g| takes.rows(&mut reads, &f.lines, id, g);
            let mut both = match of(0).and_then(|rows| Ok([rows, of(1)?])) {
                Ok(both) => both,
                Err(e) => return Ok(self.unread(&name, e)),
            };
            self.tables.with(&name, |t| {
                let Table::Held(holds, ..) = t else { return };
                for (h, rows) in holds.iter_mut().zip(&both) {
                    if let Some(own) = h.files.iter_mut().rev().skip(1).find(|own| own.lines == f.lines) {
                        own.span = Some(Span::of(rows));
                    }
                }
            });
            let (mut own, mut cut) = (BTreeMap::new(), u64::MAX);
            for (at, row) in (1..).zip(std::mem::take(&mut both[g])) {
                let at = past[k] + if mine(f) { row.chain } else { at };
                match row.body {
                    RowBody::Cut { from } => {
                        drop(own.split_off(&from));
                        cut = cut.min(from);
                    }
                    _ => own.extend(entry(row, at, b.first..=last)),
                }
            }
            if up {
                drop(kept.split_off(&cut));
                kept.append(&mut own);
                last = bottom(&kept, last);
                drop(kept.split_off(&(last + 1)));
            } else {
                drop(own.split_off(&gone));
                own.append(&mut kept);
                (kept, gone) = (own, gone.min(cut));
                if let Some(first) = top(&kept, b) {
                    return Ok(Got::Here(Some(given(kept.split_off(&first)))));
                }
            }
        }
        Ok(Got::Here((up && !kept.is_empty()).then(|| given(kept))))
    }

    /// One ask's answer; `None` while its table's take runs.
    fn answer(&self, ask: &ReadAsk) -> Option<ReadAnswer> {
        let answer = match ask {
            ReadAsk::Restore(r, mark) => {
                self.restore(r, *mark).map(|got| got.map(|pieces| ReadAnswer::Restore(r.clone(), pieces)))
            }
            ReadAsk::Back(b, mark) => self.back(b, *mark).map(|got| {
                got.map(|read| match read {
                    Some(read) => ReadAnswer::Back(b.clone(), read),
                    None => {
                        let (g, first, last) = (b.group.group, b.first, b.last);
                        let why = format!(
                            "the journal does not hold group {g}'s entries {first} to {last} under chain {mark}"
                        );
                        ReadAnswer::Short(b.clone(), Refused::journal_unreadable(why))
                    }
                })
            }),
            ReadAsk::Log(a, mark) => self.log(a, *mark).map(|got| got.map(|read| ReadAnswer::Log(*a, read))),
        };
        answer.unwrap_or_else(|e| Some(ReadAnswer::Failed(e)))
    }
}

/// A group's rows in kind 6's pieces: at most `cap` bytes of bodies a
/// piece, one row at least; the pieces tile the chain numbers from `first`
/// to `to`, each from one past the last one's end and to its last row, the
/// last piece to `to`, marked the end. No row: one piece of none.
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

/// Rows in kind 6's pieces of at most `cap` bytes of bodies, one row at
/// least, the last marked the end.
#[must_use]
pub fn pieces(rows: Vec<Row>, cap: u64) -> Vec<Piece> {
    let mut out: Vec<Piece> = Vec::new();
    let mut bytes = 0u64;
    for row in rows {
        let len = row.bytes() - u64::from(ROW_HEAD);
        match out.last_mut() {
            Some(p) if bytes + len <= cap => {
                p.last = row.chain;
                p.rows.push(row);
                bytes += len;
            }
            _ => {
                bytes = len;
                out.push(Piece { first: row.chain, last: row.chain, end: false, rows: vec![row] });
            }
        }
    }
    if let Some(p) = out.last_mut() {
        p.end = true;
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
    /// A restore's rows, in kind 6's pieces: no piece for a table not held
    /// here, whose copy must close before the restore ends.
    Restore(Restore, Vec<Piece>),
    /// A read-back's entries.
    Back(Back, BackRead),
    /// A piece of a group's log, or none held under the mark, or a table not
    /// held here.
    Log(LogAsk, Option<BackRead>),
    /// The table does not hold a read-back's entries, or was lost. It stops
    /// the process as `journal-unreadable` (132, SHELL 2.14) when the copy
    /// that asked still waits for them (`kernel`'s `Node::reads_back`),
    /// which one left unanswered would for ever.
    Short(Back, Refused),
    /// The table is lost, for every thread.
    Lost(Told),
    /// This start's own disk failed: the process must stop.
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
        let st = Arc::clone(&stop);
        let tables = Arc::clone(&reader.tables);
        let thread = thread::Builder::new()
            .name("fero-reader".into())
            .spawn(move || serve(&reader, (rx, atx, bell), &joins, &st))?;
        tables.bind(thread.thread().clone());
        Ok(ReaderThread { tx: Some(tx), answers: Some(answers), joins: Some(jtx), stop, thread: Some(thread) })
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

/// How long a group's restore waits for its resource's other group's, in
/// nanoseconds: 50 ms at most, and no longer than the other takes to come
/// (spec/SHELL.md 2.3). Two threads of one open ask within a flush of each
/// other; a reopen's two restores then read the table's lines once.
pub const PAIR_NS: u64 = 50_000_000;

/// How long the reader remembers that a group's restore went without its
/// resource's other group's, whose own then goes at once: 1 s, far past two
/// asks of one open, so a reopen long after waits for its pair again.
const APART_NS: u64 = 1_000_000_000;

/// An ask not yet answered: which thread's, and until when it may wait
/// for its pair.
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

/// Which asks go now and which wait for their pair (spec/SHELL.md 2.3).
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

/// The answers to the asks `due`, each with its place in `due`, and those
/// that wait for their table's take: a group's restore and its
/// resource's other group's, both due, read in one pass.
fn answer_due(reader: &JournalReader, due: Vec<Waiting>) -> (Vec<(usize, ReadAnswer)>, Vec<Waiting>) {
    let (mut done, mut wait) = (Vec::new(), Vec::new());
    let mut left: Vec<Option<Waiting>> = due.into_iter().map(Some).collect();
    for k in 0..left.len() {
        let Some(w) = left[k].take() else { continue };
        let pair = group_of(&w.ask).and_then(|(resource, g)| {
            let other = Some((resource, 1 - g.min(1)));
            left.iter().position(|o| o.as_ref().is_some_and(|o| group_of(&o.ask) == other))
        });
        let (ReadAsk::Restore(r, mark), Some(p)) = (&w.ask, pair) else {
            match reader.answer(&w.ask) {
                None => wait.push(w),
                Some(a) => done.push((w.from, a)),
            }
            continue;
        };
        let Some(o) = left[p].take() else { continue };
        let ReadAsk::Restore(r2, mark2) = &o.ask else { continue };
        match reader.restores(&[(r, *mark), (r2, *mark2)]) {
            Ok(None) => wait.extend([w, o]),
            Ok(Some(mut pieces)) => {
                let (b, a) = (pieces.pop().unwrap_or_default(), pieces.pop().unwrap_or_default());
                done.push((w.from, ReadAnswer::Restore(r.clone(), a)));
                done.push((o.from, ReadAnswer::Restore(r2.clone(), b)));
            }
            Err(e) => {
                done.push((w.from, ReadAnswer::Failed(e.clone())));
                done.push((o.from, ReadAnswer::Failed(e)));
            }
        }
    }
    (done, wait)
}

/// The reader's thread: every ask queued when it wakes taken, each kernel
/// thread's, and each answered on its thread's queue once its table is
/// taken. A group's restore first waits [`PAIR_NS`] at most for its
/// resource's other group's ([`Pairs`]). An ask that waits, for its pair
/// or its take, holds up no other, so a later one of its thread's may be
/// answered first; [`Asked`] puts them back in order. A change of a table
/// wakes the thread.
fn serve(reader: &JournalReader, first: Joined, joins: &Receiver<Joined>, stop: &AtomicBool) {
    let mut queues = vec![first];
    let mut asks: Vec<Waiting> = Vec::new();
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
        if asks.is_empty() && gone == queues.len() {
            return;
        }
        let due = pairs.due(&mut asks, now);
        let (done, wait) = answer_due(reader, due);
        asks.extend(wait);
        for told in reader.tells() {
            for (_, tx, bell) in &queues {
                if tx.send(ReadAnswer::Lost(told.clone())).is_ok() {
                    bell.ring();
                }
            }
        }
        for (i, answer) in done {
            let (_, tx, bell) = &queues[i];
            if tx.send(answer).is_ok() {
                bell.ring();
            }
        }
        let soon = reader.soon.take().then(|| now + crate::journal::IDLE_NS);
        match asks.iter().map(|w| w.until).filter(|u| *u > now).chain(soon).min() {
            Some(end) => thread::park_timeout(Duration::from_nanos(end.saturating_sub(clock::steady_ns()))),
            None => thread::park(),
        }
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

/// The entries of `kept` from its first on with no index missing, as an
/// answer.
fn given(kept: BTreeMap<u64, Kept>) -> BackRead {
    let first = kept.first_key_value().map_or(0, |(i, _)| *i);
    let (mut entries, mut chains) = (Vec::new(), Vec::new());
    for (_, (i, (term, at, batch))) in (first..).zip(kept).take_while(|(want, (i, _))| want == i) {
        entries.push((i, term, batch));
        chains.push(at);
    }
    BackRead { first, entries, chains }
}

/// The entry a row holds, by its index, when that is in `of`, `at` its
/// place. A member change's has no bytes (spec/HEAL.md 2.4) and takes its
/// index as any other does: a read that left it out would never go past it.
fn entry(row: Row, at: u64, of: RangeInclusive<u64>) -> Option<(u64, Kept)> {
    let (index, term, batch) = match row.body {
        RowBody::Entry { index, term, batch } => (index, term, batch),
        RowBody::Member { index, term, .. } => (index, term, Vec::new()),
        RowBody::Hard { .. } | RowBody::Cut { .. } => return None,
    };
    of.contains(&index).then_some((index, (term, at, batch)))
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
