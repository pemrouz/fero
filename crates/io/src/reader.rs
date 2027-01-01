//! The journal reader (spec/SHELL.md 2.5, spec/DISK.md 2.3): it answers
//! a reopen's restore (`NodeOut.restores`, SHELL 2.6) and Raft's
//! read-backs (SHELL 2.2), from the tables this start took.
//!
//! A table's rows are in files, in the order they are read
//! ([`parts::File`]): those of the ranges each group's `start` names, then
//! this start's own from where its lines begin to the durable mark. Every
//! row is checked under its checksum as the take checks it.
//!
//! A restore names its resource, which names its table. A group with saved
//! rows (DISK 2.7) has them loaded first, a run at a time, each read as
//! the kernel thread asks for it ([`Step`]), then the lines after their
//! mark; one whose rows the kernel still has (`Restore.anew` false) is
//! given every line. The lines are those the take read, given once, to the
//! first restore of each group; a later restore (a table closed and opened
//! again) reads the files again. The pieces (tape kind 6) number the rows
//! from 1 in the order read (DISK 2.3 step 5): both groups under `one`,
//! the group a restore names under `group` (SHELL 2.15). A restore of a
//! table whose take still runs waits and holds up no other ask. Under
//! `group` a group's restore waits [`PAIR_NS`] at most for its resource's
//! other group's, which its other thread asks a moment later, so an open
//! reads the table's lines once and not once a group (SHELL 2.3); one
//! whose rows the kernel still has was lost or given away by itself, and
//! waits for none.
//!
//! A read-back gives the top part of its range, each entry's last row, cuts
//! applied. So does a read of the log for a reader below `flow`'s ring
//! (spec/LOG.md pick 5), or the entries from an index up ([`parts`]). The
//! reader runs on a thread of its own ([`ReaderThread`]), so a read holds up
//! neither the kernel thread nor a flush.
//!
//! An ask of a table broken or held by another server is answered once
//! every kernel thread is told so ([`Told`]), as the journal's thread tells
//! of one lost: that closes the copy that asked. A restore is then answered
//! with no piece, since each one asked must end, a read-back is short, and
//! a read of the log finds none.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender, TryRecvError};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use kernel::flow::Ask;
use kernel::{Back, Feed, Restore, Row};
use wire::journal::ROW_HEAD;
use wire::start::Range;
use wire::tape::{Ends, Group};

use crate::clock;
use crate::follow::{Follower, Wakes, PACE_NS, QUICK};
use crate::lease::Error;
use crate::links::Siblings;
use crate::look::Told;
use crate::parts::{self, BackRead};
use crate::port::{Bell, PortIn, PortOut, Taker, Weigh};
use crate::ranges::Reads;
use crate::root::hex;
use crate::saves::{Cursor, Run, SavedRows};
use crate::tables::{Held, Table, Tables};
use crate::Refused;

pub use crate::follow::{Turn, Until};

/// One piece of a restore (tape kind 6): its first and last chain number,
/// what comes after it, and its rows in chain order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Piece {
    /// Its first chain number.
    pub first: u64,
    /// Its last.
    pub last: u64,
    /// What comes after it.
    pub end: Ends,
    /// The rows, in chain order.
    pub rows: Vec<Row>,
}

impl Piece {
    /// The one piece of a restore with no row (DISK 2.3 step 5).
    pub const NONE: Piece = Piece { first: 1, last: 0, end: Ends::Last, rows: Vec::new() };
}

/// One step of a restore, in the order Node takes them.
#[derive(Clone, Debug)]
pub enum Step {
    /// The steps after it are of the log of the live server at an address,
    /// which holds the group (DISK 2.13).
    Follows(Told),
    /// This start should hold the group, which it follows: its holder is
    /// asked for it (DISK 2.14).
    Wants(Group),
    /// The next run of a group's saved rows, not yet read
    /// ([`ReadAsk::Run`]).
    Next(Cursor),
    /// A run read: the rows it is of, and the run.
    Load(Arc<SavedRows>, Run),
    /// A piece of the log's rows, and the group the restore names
    /// ([`Restore::named`]).
    Boot(Group, Piece),
}

/// A run of a group's saved rows, and where the one after it is.
pub type Loaded = (Run, Option<Cursor>);

/// What a restore of a group reads: its saved rows, if it loads any, and
/// the rows of its lines after them.
type Stood = (Option<Cursor>, Vec<Row>);

/// A group this start holds, as a restore asks it: whether the copy holds
/// nothing yet, and its table's name.
struct Mine {
    of: Group,
    anew: bool,
    name: String,
    held: Arc<Held>,
}

/// Why a read of a group gives nothing.
enum Not {
    /// Its take runs, or it is lost and not yet told so.
    Taking,
    /// Another start holds it, which this one can follow: the table's name.
    Theirs(String),
    /// This start does not hold it.
    Lost,
    /// The process must stop: this start's own disk.
    Stop(Refused),
}

/// A read's answer as its thread gives it: `None` while the group's take
/// runs, and `lost` for one not held here. Another start's too: what follows
/// it is a restore ([`JournalReader::restores`]), so another read is of a hold
/// that fell.
fn answered<T>(got: Result<T, Not>, lost: T) -> Result<Option<T>, Refused> {
    match got {
        Ok(read) => Ok(Some(read)),
        Err(Not::Taking) => Ok(None),
        Err(Not::Lost | Not::Theirs(_)) => Ok(Some(lost)),
        Err(Not::Stop(r)) => Err(r),
    }
}

/// The journal reader of one server start.
#[derive(Debug)]
pub struct JournalReader {
    tables: Arc<Tables>,
    /// A piece's cap, in bytes of bodies.
    piece: u64,
    /// The tables another start holds, read as it writes them.
    follower: RefCell<Follower>,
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
        JournalReader {
            tables,
            piece,
            follower: RefCell::default(),
            tells: RefCell::default(),
            soon: Cell::default(),
            opened: Cell::default(),
        }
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

    /// Notes that group `of` must be told it is lost, and the live server that
    /// holds it.
    fn away(&self, of: Group, address: &str) -> Not {
        self.tells.borrow_mut().push((of, address.into()));
        Not::Lost
    }

    /// Group `of`, its table's name first, once its take, which is started
    /// here, is done.
    fn held(&self, of: Group) -> Result<(String, Arc<Held>), Not> {
        let (id, g) = (of.resource, of.group);
        // A table dropped is held no more, whatever has its name by now.
        if self.tables.gone(id) {
            return Err(Not::Lost);
        }
        let name = self.tables.name_of(id).ok_or_else(|| {
            let why = format!("no table this server start opened has the id {}", hex(&id));
            Not::Stop(Refused::journal_unreadable(why))
        })?;
        let wanted = self.tables.want(&name);
        wanted.map_err(|e| Not::Stop(Refused::dir_condemned(format!("the take of the table {name}: {e}"))))?;
        let got = self.tables.with(&name, g, |t| match t {
            Table::Taking(None) => Err(Not::Taking),
            Table::Taking(Some(w)) if w.follows == Some(id) => Err(Not::Theirs(name.clone())),
            Table::Taking(Some(w)) => Err(self.away(of, &w.address)),
            Table::Lost | Table::Left(_) => Err(Not::Lost),
            Table::Broken(_) => Err(self.away(of, "")),
            Table::Stopped(r) => Err(Not::Stop(r.clone())),
            Table::Held(h) => Ok(Arc::clone(h)),
        });
        Ok((name, got.unwrap_or(Err(Not::Taking))?))
    }

    /// What a read of group `of` of `name` that failed with `why` comes to:
    /// broken, or lost, which the journal's thread then tells.
    fn unread(&self, name: &str, of: Group, why: Error) -> Not {
        if self.tables.unread(name, of.group, why) {
            return self.away(of, "");
        }
        self.soon.set(true);
        Not::Taking
    }

    /// What the restores of `asks`, one resource's groups this start holds,
    /// read up to chain `mark`: each one's saved rows to load, and the rows of
    /// its lines after them: those its take read, once, and later its files
    /// read again, each once for every group.
    fn rows(&self, asks: &[&Mine], mark: u64) -> Vec<Result<Stood, Not>> {
        let takes = self.tables.takes();
        let unread = |m: &Mine, e: Error| self.unread(&m.name, m.of, e);
        let kept = |m: &&Mine| {
            let hold = m.held.hold().n;
            let log = &mut m.held.log();
            let saved = log.saved.clone().filter(|_| m.anew);
            // A take reads no line that its saved rows stand for.
            let rows = log.rows.take().filter(|_| m.anew || log.saved.is_none());
            let read = match rows {
                Some(rows) => Ok(rows),
                None => {
                    parts::grow(takes, &mut log.files, mark)?;
                    Err(log.past(!m.anew))
                }
            };
            Ok((saved.map(|s| Cursor::new(s, hold)), read))
        };
        let got: Vec<io::Result<_>> = asks.iter().map(kept).collect();
        let again = got.iter().flatten().filter_map(|(_, read)| read.as_ref().err());
        let again: Vec<Range> = again.flatten().copied().collect();
        if got.iter().flatten().any(|(_, read)| read.is_err()) {
            self.tables.read_once();
        }
        let mut reads = Reads::of(again);
        let mut read = |of: Group, lines: Vec<Range>| -> Result<Vec<Row>, Error> {
            let mut out = Vec::new();
            for r in &lines {
                out.extend(takes.rows(&mut reads, r, of.resource, of.group)?);
            }
            Ok(out)
        };
        let out = asks.iter().zip(got).map(|(m, got)| {
            let (saved, got) = got.map_err(|e| unread(m, e.into()))?;
            Ok((saved, got.or_else(|lines| read(m.of, lines)).map_err(|e| unread(m, e))?))
        });
        out.collect()
    }

    /// Answers restores of one resource asked together, given each one's
    /// durable mark: its steps, both groups' under `one` and its group's
    /// under `group`: the saved rows to load, then the rows, numbered from 1,
    /// in kind 6's pieces; or no step for a group not held here; `None` while
    /// its take runs. One pass reads all that are held, to the highest mark:
    /// no line of a group is written before its restore. One another start
    /// holds is followed: its first steps are here, the rest come with
    /// [`JournalReader::turn`].
    ///
    /// # Errors
    /// For each, what stops the server: this start's own disk.
    pub fn restores(&self, asks: &[(&Restore, u64)]) -> Vec<Result<Option<Vec<Step>>, Refused>> {
        let mine = |r: &Restore, group: u16| {
            let of = Group { resource: r.resource, group };
            // One this root held may have been dropped while it was not open
            // here, or this server was away.
            let looked = self.tables.is_gone(of.resource);
            looked.map_err(|e| Not::Stop(Refused::dir_condemned(format!("the store: {e}"))))?;
            self.held(of).map(|(name, held)| Mine { of, anew: r.anew, name, held })
        };
        let all = |(r, _): &(&Restore, u64)| -> Result<Vec<Mine>, Not> {
            r.group.map_or(vec![0, 1], |g| vec![g]).into_iter().map(|g| mine(r, g)).collect()
        };
        let stands: Vec<Result<Vec<Mine>, Not>> = asks.iter().map(all).collect();
        let held: Vec<&Mine> = stands.iter().flatten().flatten().collect();
        let mark = asks.iter().map(|(_, m)| *m).max().unwrap_or(0);
        let mut read = self.rows(&held, mark).into_iter();
        let mut follower = self.follower.borrow_mut();
        let mut answer = |((r, _), stood): (&(&Restore, u64), _)| {
            let steps = match stood {
                Ok(mine) => {
                    let stood: Vec<Result<Stood, Not>> = read.by_ref().take(Vec::len(&mine)).collect();
                    stood.into_iter().collect::<Result<(Vec<_>, Vec<_>), _>>().map(|(loads, rows)| {
                        let loads = loads.into_iter().flatten().map(Step::Next);
                        let pieces = pieces(rows.into_iter().flatten().collect(), 1, self.piece, Ends::Last);
                        loads.chain(pieces.into_iter().map(|p| Step::Boot(r.named(), p))).collect()
                    })
                }
                Err(Not::Theirs(name)) => return Ok(follower.begin(&self.tables, &name, r)),
                Err(not) => Err(not),
            };
            let steps = answered(steps, Vec::new())?;
            Ok(steps.map(|steps| [follower.end(r.named()), steps].concat()))
        };
        let out = asks.iter().zip(stands).map(&mut answer).collect();
        self.tells.borrow_mut().extend(follower.lost());
        out
    }

    /// Answers a restore, given the durable mark `mark`
    /// ([`JournalReader::restores`]).
    ///
    /// # Errors
    /// As [`JournalReader::restores`].
    pub fn restore(&self, r: &Restore, mark: u64) -> Result<Option<Vec<Step>>, Refused> {
        self.restores(&[(r, mark)]).pop().unwrap_or(Ok(None))
    }

    /// The run of a group's saved rows at `at`. `Ok(None)` while its take
    /// runs; `Some(None)` once the copy that asked is gone: its table is not
    /// held here, or was lost and taken again since.
    ///
    /// # Errors
    /// As [`JournalReader::restores`].
    pub fn run(&self, at: &Cursor) -> Result<Option<Option<Loaded>>, Refused> {
        let of = at.rows.group;
        // A run asked while the table was followed is read whoever holds it
        // now: the restore goes on.
        if at.hold == 0 {
            let read = at.run(&*self.tables.takes().disk, self.piece);
            let gone = read.is_err() && self.follower.borrow_mut().unread(&self.tables, of);
            self.tells.borrow_mut().extend(self.follower.borrow_mut().lost());
            let name = || self.tables.name_of(of.resource).unwrap_or_default();
            return match read {
                Err(e) if !gone => answered(Err(self.unread(&name(), of, e)), None),
                read => Ok(Some(read.ok())),
            };
        }
        let read = self.held(of).and_then(|(name, held)| {
            if held.hold().n != at.hold {
                return Ok(None);
            }
            at.run(&*self.tables.takes().disk, self.piece).map(Some).map_err(|e| self.unread(&name, of, e))
        });
        answered(read, None)
    }

    /// Answers a read-back, given the durable mark `mark`: the group's
    /// entries from `b.first` to `b.last` as its rows hold them (each
    /// index's last row, cuts applied), the top part of them, whole
    /// entries that end at `b.last`, at most [`parts::BACK_MOST`] bytes of
    /// batches and at least one entry. `Ok(None)` while its take runs;
    /// `Some(None)` for a table not held here, or when an index it reaches,
    /// down from the last, is not in its rows.
    ///
    /// # Errors
    /// As [`JournalReader::restores`].
    pub fn back(&self, b: &Back, mark: u64) -> Result<Option<Option<BackRead>>, Refused> {
        answered(self.part(b, false, mark), None)
    }

    /// A piece of a group's log for a reader below `flow`'s ring
    /// (spec/LOG.md pick 5), given the durable mark `mark`. A top part is
    /// [`JournalReader::back`]'s, below `to`. A feed's is the entries from
    /// its first (or from the feed's next, once fed) up, before `to`, at
    /// most [`parts::BACK_MOST`] bytes and at least one. Below 1, the log holds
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
            (_, Ask::From(from)) => (f.next.unwrap_or(from).max(1), false),
            (false, Ask::Top) => (f.next.unwrap_or(1).max(1), false),
        };
        if f.to <= first {
            return Ok(Some(Some(BackRead { first: f.to, rows: Vec::new() })));
        }
        let b = Back { group: a.group, voter: 0, first, last: f.to - 1 };
        answered(self.part(&b, !down, mark), None)
    }

    /// The entries of `b`'s range as its group's rows hold them up to
    /// `mark`: the lowest of them with `up`, else the top part
    /// ([`parts::Ask::read`]).
    fn part(&self, back: &Back, up: bool, mark: u64) -> Result<Option<BackRead>, Not> {
        if back.first == 0 || back.first > back.last {
            return Ok(None);
        }
        let ask = parts::Ask { takes: self.tables.takes(), back, opened: &self.opened };
        if let Some((files, upto)) = self.follower.borrow_mut().files(back.group) {
            // What does not read here is its holder's to find.
            return Ok(ask.read(files, up, upto).unwrap_or(None));
        }
        let (name, held) = self.held(back.group)?;
        // The reader's thread alone uses them: no lock is held over a read.
        let mut files = std::mem::take(&mut held.log().files);
        let read = ask.read(&mut files, up, mark);
        held.log().files = files;
        read.map_err(|e| self.unread(&name, back.group, e))
    }

    /// The next steps of the restores of the tables followed (DISK 2.13), as
    /// at `now`: what their holders wrote since. `watch` is called with each
    /// log file read to its end, and what ends a hold.
    pub fn turn(&self, now: u64, watch: &mut dyn FnMut(&Path, Until) -> bool) -> Turn {
        let mut turn = self.follower.borrow_mut().turn(&self.tables, self.piece, now, watch);
        self.tells.borrow_mut().append(&mut turn.lost);
        turn
    }

    /// One ask's answer; `None` while its table's take runs.
    fn answer(&self, ask: &ReadAsk) -> Option<ReadAnswer> {
        let answer = match ask {
            ReadAsk::Restore(r, mark) => {
                self.restore(r, *mark).map(|got| got.map(|steps| ReadAnswer::Restore(r.clone(), steps)))
            }
            ReadAsk::Run(at) => self.run(at).map(|got| got.map(|run| ReadAnswer::Run(run.map(Box::new)))),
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

/// Rows numbered from `first` in kind 6's pieces of at most `cap` bytes of
/// bodies, one row at least, the last saying `end`; with no row, one piece
/// that says it.
#[must_use]
pub fn pieces(rows: Vec<Row>, first: u64, cap: u64, end: Ends) -> Vec<Piece> {
    let mut out: Vec<Piece> = Vec::new();
    let mut bytes = 0u64;
    for (chain, row) in (first..).zip(rows) {
        let row = Row { chain, ..row };
        let len = row.bytes() - u64::from(ROW_HEAD);
        match out.last_mut() {
            Some(p) if bytes + len <= cap => {
                p.last = row.chain;
                p.rows.push(row);
                bytes += len;
            }
            _ => {
                bytes = len;
                out.push(Piece { first: row.chain, last: row.chain, end: Ends::More, rows: vec![row] });
            }
        }
    }
    match out.last_mut() {
        Some(p) => p.end = end,
        None => out.push(Piece { first, last: first - 1, end, rows: Vec::new() }),
    }
    out
}

/// What the kernel thread asks the reader's thread, a read of the log with
/// the durable mark when it asked.
#[derive(Clone, Debug)]
pub enum ReadAsk {
    /// A reopen's restore (or an open's).
    Restore(Restore, u64),
    /// The next run of a group's saved rows.
    Run(Cursor),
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
    /// A restore's steps: none for a table not held here, whose copy must
    /// close before the restore ends.
    Restore(Restore, Vec<Step>),
    /// The next steps of restores of a table followed (DISK 2.13).
    Next(Vec<Step>),
    /// The run asked, or none once the copy that would load it is gone.
    Run(Option<Box<Loaded>>),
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

/// The steps of a kernel thread's restores that the reader gave and Node
/// has not taken, in the order they came (spec/SHELL.md 2.15).
#[derive(Debug, Default)]
pub struct Asked {
    steps: VecDeque<Step>,
    /// Whether the first [`Step::Next`] of them is asked of the reader.
    reading: bool,
}

impl Asked {
    /// The answer to a restore: Node may take its steps, after those here.
    pub fn answer(&mut self, steps: Vec<Step>) {
        self.steps.extend(steps);
    }

    /// The run asked, in its place among the steps, with the next one's ask
    /// after it; none drops the rest of its file, whose copy is gone.
    pub fn read(&mut self, run: Option<Loaded>) {
        self.reading = false;
        let Some(k) = self.steps.iter().position(|s| matches!(s, Step::Next(_))) else { return };
        if let (Some(Step::Next(at)), Some((run, next))) = (self.steps.remove(k), run) {
            if let Some(next) = next {
                self.steps.insert(k, Step::Next(next));
            }
            self.steps.insert(k, Step::Load(at.rows, run));
        }
    }

    /// The run to ask the reader for now: the next of the saved rows once
    /// one step at most waits before it, so one is read while one is loaded,
    /// and no more of a file is held.
    pub fn ahead(&mut self) -> Option<Cursor> {
        let next = self.steps.iter().take(2).find_map(|s| match s {
            Step::Next(at) => Some(at.clone()),
            _ => None,
        });
        next.filter(|_| !std::mem::replace(&mut self.reading, true))
    }

    /// Whether a step waits here for Node alone.
    #[must_use]
    pub fn waits(&self) -> bool {
        !matches!(self.steps.front(), Some(Step::Next(_)) | None)
    }

    /// The step Node takes next, if it waits here.
    pub fn step(&mut self) -> Option<Step> {
        if self.waits() {
            self.steps.pop_front()
        } else {
            None
        }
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
    taker: Taker,
    thread: Option<JoinHandle<()>>,
}

impl ReaderThread {
    /// Starts the reader's thread on `reader`, its answers told by `bell`.
    /// It says to `siblings` whom it follows.
    ///
    /// # Errors
    /// The system's error when the thread cannot start.
    pub fn start(reader: JournalReader, bell: Bell, siblings: Arc<Siblings>) -> io::Result<ReaderThread> {
        let (tx, rx) = mpsc::sync_channel(ASKS);
        let (atx, answers) = mpsc::channel();
        let (jtx, joins) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let st = Arc::clone(&stop);
        let (wakes, taker) = Wakes::new()?;
        reader.tables.bind(taker.clone());
        let thread = thread::Builder::new()
            .name("fero-reader".into())
            .spawn(move || serve(&reader, wakes, (rx, atx, bell), &joins, &siblings, &st))?;
        Ok(ReaderThread { tx: Some(tx), answers: Some(answers), joins: Some(jtx), stop, taker, thread: Some(thread) })
    }

    /// Kernel thread's own ends under a thread a group (spec/SHELL.md
    /// 2.15): a queue of its asks, with an outbox of `cap` bytes, and a
    /// queue of their answers, each rung on `bell`. The reader takes every
    /// thread's asks queued when it wakes into one pass. None once the
    /// reader stopped.
    pub fn join(&self, cap: usize, bell: Bell) -> Option<(PortOut<ReadAsk>, PortIn<ReadAnswer>)> {
        let (tx, rx) = mpsc::sync_channel(ASKS);
        let (atx, answers) = mpsc::channel();
        self.joins.as_ref()?.send((rx, atx, bell)).ok()?;
        self.taker.wake();
        Some((PortOut::new(tx, cap, Some(self.taker.clone())), PortIn::new(answers)))
    }

    /// The kernel thread's end of the asks, with an outbox of `cap` bytes;
    /// taken once.
    pub fn port(&mut self, cap: usize) -> Option<PortOut<ReadAsk>> {
        let tx = self.tx.take()?;
        Some(PortOut::new(tx, cap, Some(self.taker.clone())))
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
        self.taker.wake();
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
/// for its pair, 0 once that came.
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

/// Whether the kernel holds nothing of what `ask` restores.
const fn anew(ask: &ReadAsk) -> bool {
    matches!(ask, ReadAsk::Restore(Restore { anew: true, .. }, _))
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
    /// every one but a group's restore, by an open, whose resource's other
    /// group's is not asked, did not go without it, and may still come in time.
    fn due(&mut self, asks: &mut Vec<Waiting>, now: u64) -> Vec<Waiting> {
        self.apart.retain(|_, until| *until > now);
        let asked: BTreeSet<([u8; 16], u16)> = asks.iter().filter_map(|w| group_of(&w.ask)).collect();
        let lone = |w: &Waiting| {
            let (resource, g) =
                group_of(&w.ask).filter(|own| w.until > 0 && anew(&w.ask) && !self.apart.contains_key(own))?;
            let other = (resource, 1 - g.min(1));
            (!asked.contains(&other)).then_some(other)
        };
        let (wait, mut due): (Vec<Waiting>, Vec<Waiting>) =
            std::mem::take(asks).into_iter().partition(|w| w.until > now && lone(w).is_some());
        let without: Vec<Option<([u8; 16], u16)>> = due.iter().map(lone).collect();
        for (w, other) in due.iter_mut().zip(&without) {
            if other.is_none() {
                w.until = 0;
            }
            if let Some(own) = group_of(&w.ask) {
                self.apart.remove(&own);
            }
        }
        self.apart.extend(without.into_iter().flatten().map(|other| (other, now.saturating_add(APART_NS))));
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
        let got = reader.restores(&[(r, *mark), (r2, *mark2)]);
        let whose = [(w.from, r.clone()), (o.from, r2.clone())];
        for ((from, r), (got, w)) in whose.into_iter().zip(got.into_iter().zip([w, o])) {
            match got {
                Ok(None) => wait.push(w),
                Ok(Some(steps)) => done.push((from, ReadAnswer::Restore(r, steps))),
                Err(e) => done.push((from, ReadAnswer::Failed(e))),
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
/// answered first; [`Asked`] puts them back in order. After the asks come
/// the next steps of the restores that go on. A change of a table wakes the
/// thread, and so does a log followed that grew; while an ask waits it looks
/// once a poll besides (`lease::Dials::poll_ns`).
fn serve(
    reader: &JournalReader,
    mut wakes: Wakes,
    first: Joined,
    joins: &Receiver<Joined>,
    siblings: &Siblings,
    stop: &AtomicBool,
) {
    let mut queues = vec![first];
    // The queue each group's restore was asked on.
    let mut asked: BTreeMap<Group, usize> = BTreeMap::new();
    let mut asks: Vec<Waiting> = Vec::new();
    let mut pairs = Pairs::default();
    // When the logs followed may next be read.
    let mut rests = 0;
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
                    Ok(ask) => {
                        if let ReadAsk::Restore(r, _) = &ask {
                            asked.insert(r.named(), from);
                        }
                        asks.push(Waiting { ask, from, until: now.saturating_add(PAIR_NS) });
                    }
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
        let give = |done: Vec<(usize, ReadAnswer)>| {
            if let Some(holders) = reader.follower.borrow_mut().holders() {
                siblings.say(holders.clone());
            }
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
        };
        let due = pairs.due(&mut asks, now);
        let (done, wait) = answer_due(reader, due);
        // Before the turn, which may read a long log of what they follow.
        give(done);
        asks.extend(wait);
        let follows = reader.follower.borrow().any();
        wakes.files(&reader.tables.takes().log(), follows);
        let mut next = rests;
        if !follows || now >= rests {
            let turn = reader.turn(now, &mut |file, until| wakes.watch(file, until));
            let to = |(g, steps)| Some((*asked.get(&g)?, ReadAnswer::Next(steps)));
            let failed = turn.failed.map(|r| (0, ReadAnswer::Failed(r)));
            give(turn.steps.into_iter().filter_map(to).chain(failed).collect());
            if follows && !turn.more {
                rests = rests.max(now.saturating_sub(QUICK * PACE_NS)) + PACE_NS;
            }
            next = if turn.more { now } else { reader.follower.borrow().looks() };
        }
        let soon = reader.soon.take().then(|| now + crate::journal::IDLE_NS);
        let next = follows.then_some(next);
        // One that waits past its pair's time waits for its take, or for a
        // table another start holds to stand to be read, which no bell tells.
        let poll = now + reader.tables.takes().dials.poll_ns;
        let waits = asks.iter().map(|w| if w.until > now { w.until } else { poll });
        let ends = waits.chain(soon).chain(next).min();
        if wakes.wait(ends.map(|end| Duration::from_nanos(end.saturating_sub(clock::steady_ns())))) {
            reader.tables.takes().naps.ended();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: u64 = 1_000_000_000;

    /// A restore of group `g` of resource `r`, and a read-back, each asked
    /// at `at`.
    fn restore(r: u8, g: u16, at: u64) -> Waiting {
        let restore = Restore { resource: [r; 16], group: Some(g), last: 1, anew: true };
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

    /// A group lost or given away by itself is read at once, and its table's
    /// next open waits as ever.
    #[test]
    fn a_group_whose_rows_are_here_waits_for_no_pair() {
        let (mut p, mut w) = (Pairs::default(), Vec::new());
        let mut lost = restore(1, 1, S);
        if let ReadAsk::Restore(r, _) = &mut lost.ask {
            r.anew = false;
        }
        assert_eq!(go(&mut p, &mut w, vec![lost], S), [(1, 1)]);
        assert_eq!(go(&mut p, &mut w, vec![restore(1, 0, S)], S), []);
    }

    /// A pair that went waits for its take, and one group's is taken first:
    /// the other's goes as soon as its own is, with no wait for a pair again.
    #[test]
    fn a_restore_whose_pair_came_never_waits_for_it_again() {
        let (mut p, mut w) = (Pairs::default(), vec![restore(1, 0, S), restore(1, 1, S)]);
        let mut due = p.due(&mut w, S);
        assert_eq!(due.len(), 2);
        assert_eq!(go(&mut p, &mut w, vec![due.remove(1)], S + 1), [(1, 1)]);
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
}
