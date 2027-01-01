//! Saving a group's rows (spec/DISK.md 2.7): the kernel thread cuts them a
//! piece a step beside its other work ([`Saves`]), and the server's one
//! `fero-save` thread ([`Saver`]) writes every group's, each to a side file
//! of `rows/` that is flushed and named once it is whole. Then the group's
//! `start` names it, and a take reads it and the lines after its mark.
//!
//! The mark is the durable mark the kernel thread heard last as it began
//! the save. It counts only as one of this hold's own lines, so a save of a
//! table lost and taken again since is dropped.
//!
//! A save the disk refuses, for room or any other error, is dropped too:
//! the old `start` stands, and the journal's thread asks again once as much
//! more is logged.
//!
//! The same thread sends saved rows to copies on other computers, and takes
//! those that come here (`fill.rs`), so a group's files are named one at a
//! time.

use std::collections::{BTreeMap, VecDeque};
use std::io;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::Arc;
use std::thread::{self, JoinHandle, Thread};
use std::time::Duration;

use kernel::saves::{Save, SaveHead};
use kernel::snap::{Piece, Tables as Judged};
use kernel::{NodeIn, Restore};
use wire::file::Header;
use wire::num::len64;
use wire::snapshot::{Head, Own, Writer};
use wire::start::Saved;
use wire::tape::Group;

use crate::clock::steady_ns;
use crate::disk::{found, shown, Handle};
use crate::fill::{Filling, Fills};
use crate::hold::{at, Hold, Takes};
use crate::links::ToLinks;
use crate::port::{Bell, PortIn};
use crate::root::{make_dir, side_of};
use crate::saves::{name, SavedRows, FOLDER};
use crate::tables::Tables;

/// The bytes of pieces a kernel thread has with the saver at most, but for
/// its last.
const ROOM: u64 = 1 << 20;

/// The bytes of pieces the saver gathers for one write. It flushes each, so
/// that a flush of the log waits behind few of them, and then sleeps as long
/// as that flush took, so the log has the disk half the time.
pub(crate) const WRITE: u64 = ROOM / 4;

/// How long a save that waits for its group is left before its next step,
/// 5 ms, so that a group that cannot go on costs a busy thread nothing.
const AGAIN_NS: u64 = 5_000_000;

/// What the saver is handed.
#[derive(Debug)]
enum Given {
    /// A step of the save a kernel thread has under way.
    Save(u64, Saving),
    /// Of saved rows on their way between two servers.
    Fill(Filling),
    /// The server stops: the thread ends, and each file not whole goes.
    Stop,
}

/// What a kernel thread hands the saver of the save it has under way.
#[derive(Debug)]
enum Saving {
    /// It begins: whose rows, their mark, their head, and the way back.
    Head(Group, u64, Box<SaveHead>, Back),
    /// The next rows.
    Rows(Piece),
    /// The tables, which end it.
    Tables(Box<Judged>),
    /// Its copy is gone.
    Gone,
}

/// What the saver tells a kernel thread.
#[derive(Debug)]
pub enum Done {
    /// It wrote so many bytes more of the pieces handed over.
    Wrote(u64),
    /// The group's `start` names the save at the entry of this index and term.
    Saved(Group, u64, u64),
    /// The rows that came for a group are named, or could not be: the restore
    /// that replaces its copy may read them.
    Filled(Restore),
}

/// The way back to a kernel thread.
#[derive(Clone, Debug)]
pub(crate) struct Back(Sender<Done>, Bell);

impl Back {
    /// Tells it `done`.
    pub(crate) fn tell(&self, done: Done) {
        if self.0.send(done).is_ok() {
            self.1.ring();
        }
    }
}

/// A kernel thread's saves: those asked, and the one whose cut is open.
#[derive(Debug)]
pub struct Saves {
    /// The groups to save, in the order asked, each with its mark once it
    /// was begun. The first is the one under way.
    asked: VecDeque<(Group, Option<u64>)>,
    /// Whether the first one's cut is open.
    open: bool,
    /// The bytes of the pieces handed over and not yet written.
    out: u64,
    /// When a save that waited may go on, in steady nanoseconds.
    again: u64,
    thread: u64,
    to: ToSaver,
    told: Sender<Done>,
    /// What the saver tells this thread.
    pub done: PortIn<Done>,
}

impl Saves {
    /// The journal's thread asks for a save of `g`.
    pub fn ask(&mut self, g: Group) {
        let waits = self.asked.iter().skip(usize::from(self.open)).any(|(o, _)| *o == g);
        if !waits {
            self.asked.push_back((g, None));
        }
    }

    /// The saver wrote `bytes` more.
    pub fn written(&mut self, bytes: u64) {
        self.out = self.out.saturating_sub(bytes);
    }

    /// Whether there is a group to save.
    #[must_use]
    pub fn any(&self) -> bool {
        !self.asked.is_empty()
    }

    /// The input that takes a save one step on, `mark` the stream's durable
    /// mark now; none while no group is to be saved, the saver has enough to
    /// write, or the first waits.
    pub fn next(&mut self, mark: u64, now: impl Fn() -> u64) -> Option<NodeIn<'static>> {
        let (group, begun) = self.asked.front_mut()?;
        if self.out >= ROOM || (!self.open && self.again > 0 && now() < self.again) {
            return None;
        }
        let begins = begun.is_none();
        begun.get_or_insert(mark);
        Some(NodeIn::Save { group: *group, begins })
    }

    /// What that step gave: whether another can follow at once. A save that
    /// waits lets the next one go first.
    pub fn gave(&mut self, save: Save, bell: &Bell, now: impl Fn() -> u64) -> bool {
        let given = match save {
            Save::Waits => {
                self.asked.rotate_left(1);
                self.again = now().saturating_add(AGAIN_NS);
                return false;
            }
            Save::Head(head) => {
                let Some(&(group, mark)) = self.asked.front() else { return false };
                self.open = true;
                Saving::Head(group, mark.unwrap_or(0), head, Back(self.told.clone(), bell.clone()))
            }
            Save::Rows(p) => {
                self.out += p.bytes();
                Saving::Rows(p)
            }
            Save::Tables(t) => Saving::Tables(t),
            Save::Gone => Saving::Gone,
        };
        if matches!(given, Saving::Tables(_) | Saving::Gone) {
            self.asked.pop_front();
            self.open = false;
        }
        self.to.give(Given::Save(self.thread, given));
        true
    }

    /// What Node says of saved rows on their way between two servers, but
    /// that those which came are taken ([`Saves::take`]).
    pub(crate) fn fill(&self, f: Filling) {
        self.to.fill(f);
    }

    /// The rows that came for `group`, saved at `index`, replace its copy
    /// here, whose Raft term and vote are `hard`; `mark` is the stream's
    /// durable mark, past each line the copy wrote. `restore` comes back
    /// ([`Done::Filled`]) once its `start` names them.
    pub(crate) fn take(&self, group: Group, index: u64, hard: (u64, u64), mark: u64, restore: Restore, bell: &Bell) {
        let back = Back(self.told.clone(), bell.clone());
        self.to.fill(Filling::Take { group, index, hard, mark, restore, back });
    }
}

/// The thread that writes them, one a server.
#[derive(Debug)]
pub struct Saver {
    tx: ToSaver,
    thread: Option<JoinHandle<()>>,
}

/// The way to the saver.
#[derive(Clone, Debug)]
pub struct ToSaver(Sender<Given>, Thread);

impl ToSaver {
    /// Hands it `given`. One that ended was stopped with the server, and no
    /// save counts.
    fn give(&self, given: Given) {
        if self.0.send(given).is_ok() {
            self.1.unpark();
        }
    }

    /// Hands it what it must know of saved rows on their way between two
    /// servers.
    pub(crate) fn fill(&self, f: Filling) {
        self.give(Given::Fill(f));
    }

    /// Kernel thread `thread`'s saves.
    #[must_use]
    pub fn saves(&self, thread: u64) -> Saves {
        let (told, done) = mpsc::channel();
        let done = PortIn::new(done);
        let asked = VecDeque::new();
        Saves { asked, open: false, out: 0, again: 0, thread, to: self.clone(), told, done }
    }
}

impl Saver {
    /// Starts it for `tables`.
    ///
    /// # Errors
    /// The system's error when the thread cannot start.
    pub fn start(tables: Arc<Tables>) -> io::Result<Saver> {
        let (tx, rx) = mpsc::channel();
        let thread = thread::Builder::new().name("fero-save".into()).spawn(move || serve(&tables, &rx))?;
        Ok(Saver { tx: ToSaver(tx, thread.thread().clone()), thread: Some(thread) })
    }

    /// The way to it.
    #[must_use]
    pub fn way(&self) -> ToSaver {
        self.tx.clone()
    }

    /// Gives it the server's links, and the most bytes a second of saved rows
    /// it sends on all of them.
    pub fn links(&self, links: ToLinks, rate: u64) {
        self.tx.fill(Filling::Links(links, rate));
    }
}

impl Drop for Saver {
    fn drop(&mut self) {
        self.tx.give(Given::Stop);
        crate::port::finish(self.thread.take());
    }
}

/// The saver's loop: every kernel thread's save under way, by the thread, and
/// beside them the rows on their way between servers. Before its first it
/// gives back the room dead starts left.
fn serve(tables: &Arc<Tables>, rx: &Receiver<Given>) {
    let _ = tables.give_back();
    let mut under: BTreeMap<u64, Under> = BTreeMap::new();
    let mut fills = Fills::new(Arc::clone(tables));
    loop {
        let wait = fills.send();
        let (thread, given) = match rx.try_recv() {
            Ok(Given::Save(thread, given)) => (thread, given),
            Ok(Given::Fill(f)) => {
                fills.hear(f);
                continue;
            }
            Err(TryRecvError::Empty) => {
                match wait {
                    Some(wait) => thread::park_timeout(wait),
                    None => thread::park(),
                }
                continue;
            }
            Ok(Given::Stop) | Err(TryRecvError::Disconnected) => return,
        };
        match given {
            Saving::Head(group, mark, head, back) => {
                let file = Writing::begin(tables, group, mark, &head).ok().flatten();
                under.insert(thread, Under { file, unsaid: 0, back });
            }
            Saving::Rows(p) => {
                let Some(u) = under.get_mut(&thread) else { continue };
                u.unsaid += p.bytes();
                let more = u.unsaid >= WRITE;
                u.file = u.file.take().and_then(|w| w.rows(&p, more).ok());
                if more {
                    u.tell();
                }
            }
            Saving::Tables(t) => {
                let Some(mut u) = under.remove(&thread) else { continue };
                if let Some(Ok(Some((group, file)))) = u.file.take().map(|w| w.end(tables, *t)) {
                    u.back.tell(Done::Saved(group, file.index, file.term));
                }
            }
            Saving::Gone => drop(under.remove(&thread)),
        }
    }
}

/// A kernel thread's save under way: its file, none once it was dropped,
/// and the bytes of its pieces taken and not yet told, which are told at its
/// end however it ends.
struct Under {
    file: Option<Writing>,
    unsaid: u64,
    back: Back,
}

impl Under {
    /// Tells the kernel thread it has room again.
    fn tell(&mut self) {
        let bytes = std::mem::take(&mut self.unsaid);
        if bytes > 0 {
            self.back.tell(Done::Wrote(bytes));
        }
    }
}

impl Drop for Under {
    fn drop(&mut self) {
        self.tell();
    }
}

/// A rows file being written under its side name, which goes with it.
#[derive(Debug)]
pub(crate) struct Side {
    pub(crate) takes: Takes,
    /// The group's folder, open: its hold stands in it.
    folder: Handle,
    pub(crate) path: PathBuf,
    h: Handle,
}

impl Side {
    /// Begins a file of `table`'s group `hold` is of, in the folder the hold
    /// stands in, its side name `name`'s.
    pub(crate) fn begin(takes: &Takes, table: &str, hold: &Hold, name: &str) -> io::Result<Side> {
        let (takes, folder) = (takes.clone(), takes.stands(table, hold)?);
        let rows = at(&folder).join(FOLDER);
        make_dir(&*takes.disk, &rows)?;
        let path = side_of(&rows.join(name), takes.word);
        // One of an earlier save that ended at the same index.
        found(takes.disk.remove_file(&path))?;
        let h = takes.disk.create_new(&path)?;
        Ok(Side { takes, folder, path, h })
    }

    /// Writes `bytes` at `at`.
    pub(crate) fn put(&self, at: u64, bytes: &[u8]) -> io::Result<()> {
        self.takes.disk.write_all_at(&self.h, at, bytes)
    }

    /// Flushes what was written, then rests as long as that took, so the log
    /// has the disk half the time.
    pub(crate) fn rest(&self) -> io::Result<()> {
        let begun = steady_ns();
        self.takes.disk.sync_data(&self.h)?;
        thread::sleep(Duration::from_nanos(steady_ns().saturating_sub(begun)));
        Ok(())
    }

    /// Gives the file, written whole, its name `name`: flushed, and each
    /// folder it is under. Its path, which names it once this folder is
    /// closed.
    pub(crate) fn name(self, name: &str) -> io::Result<PathBuf> {
        let (d, folder) = (&*self.takes.disk, at(&self.folder));
        let whole = folder.join(FOLDER).join(name);
        d.sync_all(&self.h)?;
        d.rename(&self.path, &whole)?;
        d.sync_dir(&folder.join(FOLDER))?;
        d.sync_dir(&folder)?;
        Ok(shown(&whole))
    }
}

impl Drop for Side {
    fn drop(&mut self) {
        let _ = found(self.takes.disk.remove_file(&self.path));
    }
}

/// A saved rows file being written.
struct Writing {
    side: Side,
    table: String,
    /// The rows it will hold; their path and size once it is whole.
    rows: SavedRows,
    hard: (u64, u64),
    w: Writer,
    /// The bytes not yet written, and where they go.
    bytes: Vec<u8>,
    at: u64,
}

impl Writing {
    /// Begins `group`'s file, in the folder its hold stands in; none when
    /// this start does not hold it.
    fn begin(tables: &Tables, group: Group, mark: u64, head: &SaveHead) -> io::Result<Option<Writing>> {
        let Some(table) = tables.name_of(group.resource) else { return Ok(None) };
        let Some(held) = tables.held(&table, group.group) else { return Ok(None) };
        let takes = tables.takes();
        let hold = held.hold();
        let file = Saved { hold: hold.n, word: takes.word, index: head.index, term: head.term };
        let side = Side::begin(takes, &table, &hold, &name(&file))?;
        drop(hold);
        let mut bytes = Vec::new();
        let (term, vote) = head.hard;
        let w = Writer::new(
            &mut bytes,
            &Head {
                header: Header { epoch: takes.word, member: takes.member },
                own: Own { mark, term, vote },
                group,
                index: head.index,
                term: head.term,
                offset: head.offset,
                voters: &head.config.voters,
                learners: &head.config.learners,
                config_at: head.config.at,
                cursor: &head.cursor,
            },
        );
        let rows = SavedRows { group, file, path: PathBuf::new(), mark, offset: head.offset, bytes: 0 };
        Ok(Some(Writing { side, table, rows, hard: head.hard, w, bytes, at: 0 }))
    }

    /// The rows of `p`, written out with those before them when `out`.
    fn rows(mut self, p: &Piece, out: bool) -> io::Result<Writing> {
        for (r, x) in p.rows() {
            self.w.row(&mut self.bytes, &r, &x);
        }
        if out {
            self.side.put(self.at, &self.bytes)?;
            self.at += len64(&self.bytes);
            self.bytes.clear();
            self.side.rest()?;
        }
        Ok(self)
    }

    /// Ends the file, which is named; then the group's `start` names it: its
    /// group and index, if so.
    fn end(mut self, tables: &Tables, t: Judged) -> io::Result<Option<(Group, Saved)>> {
        let (seal, sealed) = t.end(self.w, &mut self.bytes);
        self.side.put(self.at, &self.bytes)?;
        self.side.put(seal, &sealed)?;
        let path = self.side.name(&name(&self.rows.file))?;
        let rows = SavedRows { bytes: self.at + len64(&self.bytes), path, ..self.rows };
        let of = (rows.group, rows.file);
        Ok(tables.saved(&self.table, rows, self.hard)?.then_some(of))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn g(group: u16) -> Group {
        Group { resource: [1; 16], group }
    }

    /// A thread's saves, and what the saver would be given.
    fn saves() -> (Saves, Receiver<Given>) {
        let (tx, rx) = mpsc::channel();
        (ToSaver(tx, thread::current()).saves(3), rx)
    }

    fn asked(i: Option<NodeIn<'static>>) -> Option<(u16, bool)> {
        i.map(|i| match i {
            NodeIn::Save { group, begins } => (group.group, begins),
            i => panic!("{i:?}"),
        })
    }

    /// A save that waits lets the next group's go first, after a rest, and
    /// goes on with the mark it began at.
    #[test]
    fn a_save_that_waits_lets_the_next_go_first() {
        let (mut s, _rx) = saves();
        for group in [0, 1, 0] {
            s.ask(g(group));
        }
        assert_eq!(asked(s.next(5, || 0)), Some((0, true)));
        assert!(!s.gave(Save::Waits, &Bell::default(), || 0));
        assert_eq!(asked(s.next(6, || AGAIN_NS - 1)), None);
        assert_eq!(asked(s.next(6, || AGAIN_NS)), Some((1, true)));
        assert!(s.gave(Save::Gone, &Bell::default(), || AGAIN_NS));
        assert_eq!(s.asked, [(g(0), Some(5))]);
        assert_eq!(asked(s.next(7, || AGAIN_NS)), Some((0, false)));
        assert_eq!(s.asked, [(g(0), Some(5))]);
        assert!(s.gave(Save::Gone, &Bell::default(), || AGAIN_NS) && !s.any());
        assert_eq!(asked(s.next(7, || AGAIN_NS)), None);
    }

    /// A save makes no step while the saver has [`ROOM`] bytes to write, and
    /// one asked again while its cut is open is another, after it.
    #[test]
    fn a_save_waits_for_the_savers_room() {
        let (mut s, _rx) = saves();
        s.ask(g(0));
        assert_eq!(asked(s.next(5, || 0)), Some((0, true)));
        (s.open, s.out) = (true, ROOM);
        s.ask(g(0));
        assert_eq!(asked(s.next(6, || 0)), None);
        s.written(1);
        assert_eq!(asked(s.next(6, || 0)), Some((0, false)));
        assert!(s.gave(Save::Gone, &Bell::default(), || 0));
        assert_eq!(asked(s.next(6, || 0)), Some((0, true)));
    }

    /// A save's bytes are told as they are written, and the rest at its end,
    /// however it ends, so its kernel thread has all its room again.
    #[test]
    fn a_save_that_ends_gives_its_room_back() {
        let (to, told) = mpsc::channel();
        let mut u = Under { file: None, unsaid: 7, back: Back(to, Bell::default()) };
        u.tell();
        u.unsaid = 5;
        drop(u);
        let wrote = |d| if let Done::Wrote(n) = d { n } else { 0 };
        assert_eq!(told.iter().map(wrote).collect::<Vec<_>>(), [7, 5]);
    }
}
