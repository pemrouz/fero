//! Saved rows on their way between two servers (spec/DISK.md 2.15), on the
//! saver's thread. A leader's kernel thread says to whom its group's newest
//! go, and they go in `SNAPSHOT`s behind that link's other frames. Those that
//! come here are written to a side file and read whole; then Node is given
//! their head, and says whether they replace the copy here.

use std::collections::VecDeque;
use std::io;
use std::sync::Arc;
use std::time::Duration;

use kernel::Restore;
use rule::rule;
use wire::file::Header;
use wire::frame;
use wire::num::{ix64, len64};
use wire::raft::{Head, MOST};
use wire::raft_heal::{self, put_first_chunk, FirstChunk, Message, Snapshot, SnapshotHead, Verb, CHUNK_MOST};
use wire::snapshot::{self, put_own, Own, OWN};
use wire::start::Saved;
use wire::tape::Group;

use crate::clock::steady_ns;
use crate::disk::{Disk, Handle};
use crate::links::{Out, Outgoing, ToLinks, SAVER};
use crate::saver::{Back, Done, Side, WRITE};
use crate::saves::{begins, came, part, Cursor, SavedRows};
use crate::tables::Tables;

/// The rows files a server takes at once at most.
const AT_ONCE: usize = 2;

/// The bytes of a file on its link's queue at most: a slow link's other
/// frames wait behind no more.
const QUEUED: u64 = 4 * CHUNK_MOST;

/// How far a file goes past what the one it goes to says is on its disk: the
/// chunks that wait there for the disk are no more.
const UNKEPT: u64 = 4 << 20;

/// How far the sending may run ahead of the byte rate after a rest, 5 ms: a
/// thread that wakes late loses none of it.
const AHEAD_NS: u64 = 5_000_000;

/// How long a link thread's full queue is left.
const FULL: Duration = Duration::from_millis(1);

/// What the saver hears of saved rows on their way between two servers.
#[derive(Debug)]
pub(crate) enum Filling {
    /// The server's links, and the most bytes a second sent on all of them.
    Links(ToLinks, u64),
    /// Node: the group's newest go to the member on `link`, under `head`.
    Send { link: u32, head: Head },
    /// Node: those that came for a group are not taken, which their sender is
    /// told. A link thread too, where the link ended before Node was given
    /// their head.
    Drop(Group),
    /// Node: those that came for `group`, saved at `index`, replace its copy,
    /// whose Raft term and vote are `hard` and whose lines are all at or
    /// below `mark`. Then `restore` may be read.
    Take { group: Group, index: u64, hard: (u64, u64), mark: u64, restore: Restore, back: Back },
    /// A link thread: a `SNAPSHOT` alone in its frame came on `link`.
    Came { link: u32, frame: Vec<u8> },
    /// A link thread: the member link ended.
    Down { link: u32 },
    /// A link thread: the link's socket took `bytes` of what was sent.
    Wrote { link: u32, bytes: u64 },
}

/// A file on its way to another server.
#[derive(Debug)]
struct Goes {
    link: u32,
    head: Head,
    h: Handle,
    size: u64,
    /// Where the next chunk begins, in the file.
    at: u64,
    /// The bytes on the link's queue.
    queued: u64,
    /// Where what the other one has on its disk ends, in the file.
    kept: u64,
}

/// A file that comes here.
#[derive(Debug)]
struct Comes {
    /// The link it comes on; none once that ended.
    link: Option<u32>,
    head: Head,
    table: String,
    side: Side,
    file: Saved,
    /// Its size once whole, what came, and what of that is flushed.
    size: u64,
    at: u64,
    flushed: u64,
    /// The rows, once the file came whole and Node was given its head.
    whole: Option<SavedRows>,
}

/// The files on their way, both ways.
#[derive(Debug)]
pub(crate) struct Fills {
    tables: Arc<Tables>,
    links: Option<(ToLinks, u64)>,
    goes: VecDeque<Goes>,
    comes: Vec<Comes>,
    /// When the byte rate lets the next chunk go, in steady nanoseconds.
    next: u64,
}

impl Fills {
    pub(crate) fn new(tables: Arc<Tables>) -> Fills {
        Fills { tables, links: None, goes: VecDeque::new(), comes: Vec::new(), next: 0 }
    }

    /// Takes what the saver heard.
    pub(crate) fn hear(&mut self, f: Filling) {
        match f {
            Filling::Links(links, rate) => self.links = Some((links, rate.max(1))),
            Filling::Send { link, head } => {
                self.goes.retain(|g| (g.link, g.head.group) != (link, head.group));
                match self.newest(head.group) {
                    Some((h, size)) => self.goes.push_back(Goes { link, head, h, size, at: 0, queued: 0, kept: 0 }),
                    None => self.unsent(link, &head),
                }
            }
            Filling::Drop(group) => {
                let its = |c: &Comes| c.whole.is_some() && c.head.group == group;
                let Some(k) = self.comes.iter().position(its) else { return };
                let c = self.comes.swap_remove(k);
                c.link.into_iter().for_each(|link| self.refuse(link, &c.head));
            }
            Filling::Take { group, index, hard, mark, restore, back } => {
                let its = |c: &Comes| c.whole.is_some() && c.head.group == group && c.file.index == index;
                if let Some(k) = self.comes.iter().position(its) {
                    let c = self.comes.swap_remove(k);
                    let (link, head) = (c.link, c.head);
                    // What the disk refuses leaves the copy it has, and its
                    // sender is told.
                    if !c.named(&self.tables, hard, mark).unwrap_or(false) {
                        link.into_iter().for_each(|link| self.refuse(link, &head));
                    }
                }
                back.tell(Done::Filled(restore));
            }
            Filling::Came { link, frame } => self.came(link, &frame),
            Filling::Down { link } => {
                self.goes.retain(|g| g.link != link);
                self.comes.retain(|c| c.link != Some(link) || c.whole.is_some());
                self.comes.iter_mut().filter(|c| c.link == Some(link)).for_each(|c| c.link = None);
            }
            Filling::Wrote { link, bytes } => {
                let mut bytes = bytes;
                for g in self.goes.iter_mut().filter(|g| g.link == link) {
                    let of = bytes.min(g.queued);
                    g.queued -= of;
                    bytes -= of;
                }
            }
        }
    }

    /// Group `group`'s newest saved rows here, open, and their size. An open
    /// file is read to its end whatever becomes of its name.
    fn newest(&self, group: Group) -> Option<(Handle, u64)> {
        let held = self.tables.held(&self.tables.name_of(group.resource)?, group.group)?;
        let rows = held.log().saved.clone()?;
        let h = self.tables.takes().disk.open_read(&rows.path).ok()?;
        Some((h, rows.bytes))
    }

    /// Sends the next chunk, if one may go: how long until another can, or
    /// none while that waits for what is heard next.
    pub(crate) fn send(&mut self) -> Option<Duration> {
        let (links, rate) = self.links.as_mut()?;
        if !links.flush().unwrap_or(true) {
            return Some(FULL);
        }
        let k = self.goes.iter().position(|g| g.queued < QUEUED && g.at < g.kept + UNKEPT)?;
        let now = steady_ns();
        if now < self.next {
            return Some(Duration::from_nanos(self.next - now));
        }
        // One link's file and then another's.
        let mut g = self.goes.remove(k)?;
        let Ok(frame) = g.chunk(&*self.tables.takes().disk) else {
            self.unsent(g.link, &g.head);
            return Some(Duration::ZERO);
        };
        let bytes = len64(&frame);
        let takes = rule!("bulk-rate-cap.1", bytes.saturating_mul(1_000_000_000) / *rate, off = 0);
        self.next = self.next.max(now.saturating_sub(AHEAD_NS)) + takes;
        let _ = links.try_send(Out::Sealed { thread: SAVER, link: g.link, frame: Outgoing::whole(frame) });
        if g.at < g.size {
            g.queued += bytes;
            self.goes.push_back(g);
        }
        Some(Duration::ZERO)
    }

    /// Tells the Node here that the rows it sends under `head` do not go, as
    /// the member would.
    fn unsent(&mut self, link: u32, head: &Head) {
        self.tell_node(link, head.group, back(head, Snapshot::Lost));
    }

    /// Has the thread of `link` hand the kernel thread of `group` a frame, as
    /// if it came on that link.
    fn tell_node(&mut self, link: u32, group: Group, frame: Vec<u8>) {
        if let Some((links, _)) = &mut self.links {
            let _ = links.try_send(Out::Came { link, group, frame });
        }
    }

    /// A `SNAPSHOT` came on `link`. The word that a file did not come ends its
    /// sending, and Node hears it too; the word of how much is kept lets more
    /// of it go.
    fn came(&mut self, link: u32, bytes: &[u8]) {
        let m = frame::messages(bytes).next();
        let Some(Ok(m)) = m.map(|m| raft_heal::read(m.verb, m.flags, m.body, MOST)) else { return };
        let (first, last, place, bytes) = match m.verb {
            Verb::Snapshot(Snapshot::Chunk { first, last, place, bytes }) => (first, last, place, bytes),
            Verb::Snapshot(Snapshot::Lost) => {
                return self.goes.retain(|g| (g.link, g.head.group) != (link, m.head.group));
            }
            Verb::Snapshot(Snapshot::Kept(place)) => {
                let its = |g: &&mut Goes| (g.link, g.head.group) == (link, m.head.group);
                return self.goes.iter_mut().filter(its).for_each(|g| g.kept = g.kept.max(OWN.saturating_add(place)));
            }
            _ => return,
        };
        if first.is_some_and(|h| !self.begins(link, &m.head, &h)) {
            return self.refuse(link, &m.head);
        }
        // Of one refused, or that gave way, the rest is passed over.
        let its = |c: &Comes| c.link == Some(link) && c.head.group == m.head.group && c.whole.is_none();
        let Some(k) = self.comes.iter().position(its) else { return };
        match self.comes[k].takes(&*self.tables.takes().disk, place, bytes, last) {
            Ok(Took::More) => {}
            Ok(Took::Kept(place)) => self.answer(link, &m.head, Snapshot::Kept(place)),
            Ok(Took::Whole(head)) => self.tell_node(link, m.head.group, head),
            Err(_) => {
                self.comes.swap_remove(k);
                self.refuse(link, &m.head);
            }
        }
    }

    /// Tells the sender of a file under `head`, on `link`, that it did not
    /// come.
    fn refuse(&mut self, link: u32, head: &Head) {
        self.answer(link, head, Snapshot::Lost);
    }

    /// Tells the sender of a file under `head`, on `link`, `word` of it.
    fn answer(&mut self, link: u32, head: &Head, word: Snapshot<'_>) {
        if let Some((links, _)) = &mut self.links {
            let frame = Outgoing::whole(back(head, word));
            let _ = links.try_send(Out::Sealed { thread: SAVER, link, frame });
        }
    }

    /// Begins a file that comes on `link` under `head`; false where it is
    /// refused: two others come, its group has one of as late a leader or one
    /// that Node judges, or the disk or the group's hold says no.
    fn begins(&mut self, link: u32, head: &Head, first: &SnapshotHead<'_>) -> bool {
        let had = self.comes.iter().position(|c| c.head.group == head.group);
        if let Some(k) = had {
            let c = &self.comes[k];
            let gives_way = c.link == Some(link) || c.head.term < head.term;
            if c.link.is_some() && (c.whole.is_some() || !gives_way) {
                return false;
            }
            let c = self.comes.swap_remove(k);
            if let Some(other) = c.link.filter(|l| *l != link) {
                self.refuse(other, &c.head);
            }
        }
        if rule!("healing-self.18", self.comes.len() >= AT_ONCE, off = false) {
            return false;
        }
        let begun = self.begun(link, head, first);
        begun.map(|c| self.comes.push(c)).is_some()
    }

    /// The file `head` and `first` begin, in the folder its group's hold
    /// stands in; none when this start does not hold it.
    fn begun(&self, link: u32, head: &Head, first: &SnapshotHead<'_>) -> Option<Comes> {
        let (group, takes) = (head.group, self.tables.takes());
        let table = self.tables.name_of(group.resource)?;
        let held = self.tables.held(&table, group.group)?;
        let hold = held.hold();
        let side = Side::begin(takes, &table, &hold, "came").ok()?;
        let file = Saved { hold: hold.n, word: takes.word, index: first.index, term: first.term };
        let size = first.size.checked_add(OWN)?;
        let (link, whole) = (Some(link), None);
        drop(hold);
        Some(Comes { link, head: *head, table, side, file, size, at: OWN, flushed: OWN, whole })
    }
}

impl Goes {
    /// The frame of the next chunk.
    fn chunk(&mut self, d: &dyn Disk) -> io::Result<Vec<u8>> {
        let bad = || io::Error::from(io::ErrorKind::InvalidData);
        let begins = if self.at == 0 { begins(d, &self.h)? } else { Vec::new() };
        let first = match self.at {
            0 => Some(snapshot::head(&begins).map_err(|_| bad())?.0),
            _ => None,
        };
        let at = self.at.max(OWN);
        let bytes = part(d, &self.h, at, ix64(CHUNK_MOST.min(self.size.saturating_sub(at))))?;
        if bytes.is_empty() {
            return Err(bad());
        }
        self.at = at + len64(&bytes);
        let last = self.at == self.size;
        framed(|f| match first {
            Some(h) => {
                let (voters, learners): (Vec<u64>, Vec<u64>) = (h.voters.iter().collect(), h.learners.iter().collect());
                let (index, term, size) = (h.index, h.term, self.size - OWN);
                let c = FirstChunk { index, term, voters: &voters, learners: &learners, size, last, bytes: &bytes };
                put_first_chunk(f, &self.head, &c)
            }
            None => {
                let chunk = Snapshot::Chunk { first: None, last, place: at - OWN, bytes: &bytes };
                raft_heal::put(f, &Message { head: self.head, verb: Verb::Snapshot(chunk) })
            }
        })
        .ok_or_else(bad)
    }
}

/// What a chunk taken gives.
enum Took {
    /// Nothing to say.
    More,
    /// What came before this place, in what the chunks carry, is flushed.
    Kept(u64),
    /// The file reads whole and is what its first chunk said: the frame that
    /// gives Node its head.
    Whole(Vec<u8>),
}

impl Comes {
    /// Takes the chunk of `bytes` at `place`, the last of them if `last`.
    fn takes(&mut self, d: &dyn Disk, place: u64, bytes: &[u8], last: bool) -> io::Result<Took> {
        let bad = || io::Error::from(io::ErrorKind::InvalidData);
        let to = self.at + len64(bytes);
        if OWN + place != self.at || to > self.size || last != (to == self.size) {
            return Err(bad());
        }
        self.side.put(self.at, bytes)?;
        self.at = to;
        if last {
            // What it says of its own copy is not known before Node takes it.
            self.side.put(0, &self.own(0, (0, 0)))?;
        }
        if last || self.at - self.flushed >= WRITE {
            self.side.rest()?;
            self.flushed = self.at;
        }
        // Off, its first part is used.
        if !rule!("raft-snapshot.8", last, off = true) {
            return Ok(if self.flushed == self.at { Took::Kept(self.at - OWN) } else { Took::More });
        }
        let (group, member) = (self.head.group, self.side.takes.member);
        let rows = SavedRows::read(d, self.side.path.clone(), self.file, group, member).map_err(|_| bad())?;
        let mut next = last.then(|| Cursor::new(Arc::new(rows.clone()), self.file.hold, 0));
        while let Some(at) = next {
            next = at.run(d, WRITE).map_err(|_| bad())?.1;
        }
        self.whole = Some(rows);
        let Saved { index, term, .. } = self.file;
        let (voters, learners, size): (&[u64], &[u64], _) = (&[], &[], self.size - OWN);
        let c = FirstChunk { index, term, voters, learners, size, last: true, bytes: &[] };
        framed(|f| put_first_chunk(f, &self.head, &c)).map(Took::Whole).ok_or_else(bad)
    }

    /// What the file says of its own copy.
    fn own(&self, mark: u64, (term, vote): (u64, u64)) -> Vec<u8> {
        let takes = &self.side.takes;
        let mut own = Vec::new();
        put_own(&mut own, &Header { epoch: takes.word, member: takes.member }, &Own { mark, term, vote });
        own
    }

    /// The file is the newest of its group, whose copy here it replaces: it
    /// says so of itself, is named, and then the group's `start` names it
    /// (`raft-snapshot.9`); false where its hold is over. No line of this hold
    /// is below the ones it began with, so where its copy wrote none the mark
    /// is the line before them.
    fn named(self, tables: &Tables, hard: (u64, u64), mark: u64) -> io::Result<bool> {
        let Some(held) = tables.held(&self.table, self.head.group.group) else { return Ok(false) };
        let own_from = Some(held.hold()).filter(|h| h.n == self.file.hold).map(|h| h.start.own_from);
        let (Some(own_from), Some(rows)) = (own_from, self.whole.clone()) else { return Ok(false) };
        let mark = mark.max(own_from.saturating_sub(1));
        self.side.put(0, &self.own(mark, hard))?;
        // Its name says to every later reader that the log begins after it.
        let path = self.side.name(&came(&self.file))?;
        tables.filled(&self.table, SavedRows { path, mark, ..rows }, hard)
    }
}

/// A frame of the one message `put` writes; none past its cap.
fn framed(put: impl FnOnce(&mut Vec<u8>) -> Result<(), wire::Refused>) -> Option<Vec<u8>> {
    let mut f = Vec::new();
    frame::begin(&mut f);
    put(&mut f).ok()?;
    frame::seal(&mut f, frame::VERSION, &[]).ok()?;
    Some(f)
}

/// The frame that tells the sender of a file under `head` `word` of it.
fn back(head: &Head, word: Snapshot<'_>) -> Vec<u8> {
    let head = Head { from: head.to, to: head.from, ..*head };
    framed(|f| raft_heal::put(f, &Message { head, verb: Verb::Snapshot(word) })).unwrap_or_default()
}
