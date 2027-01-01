//! Servers each on a computer of its own (`far`; spec/DISK.md 2.15, 5.2):
//! each saves its groups, and one whose copy is far behind is given the
//! newest saved rows of its leader.
//!
//! The world's stand-in for `io`'s sender and for what takes the rows in, in
//! a small form of its own. Node says who is sent a file and what becomes of
//! one that came ([`Fill`]); between the two it goes as a link's own frames,
//! which no Node sees. A server's `start` of a group is here its newest rows
//! file ([`Far::newest`]), and a restore is given the lines past its mark.
//!
//! **What the monitors read.** A file stands for the entries it was made of,
//! so the log view of a copy that took one names them, by their rows in the
//! logs of the servers that have them ([`at`]).
//!
//! Every draw here is a stream's of its own, and nothing here runs where
//! [`Far::on`] is false.

use crate::exec::Out;
use crate::full::{FullConfig, FullWorld, Item, Link, Msg};
use crate::full_disk::GroupLog;
use crate::full_machines::Changes;
use crate::full_root::{at, Name};
use crate::full_saves::File;
use crate::num::{ix, ix64, len64};
use crate::rng::{mix, Rng};
use alloc::collections::BTreeMap;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use kernel::found::Held;
use kernel::{Fill, Restore, Row};
use wire::file::Header;
use wire::frame;
use wire::raft::{Head, MOST};
use wire::raft_heal::{self, Message, Snapshot, SnapshotHead, Verb};
use wire::snapshot::{self, Own, OWN};
use wire::tape::Group;

impl FullConfig {
    /// `far` (spec/DISK.md 5.2): `base`'s servers, each saving its groups,
    /// with no scripted frames, `disk`'s flushes and crashes that last; in
    /// half the seeds two servers first start late.
    pub const FAR: FullConfig = FullConfig {
        name: "far",
        scripted: false,
        e01: true,
        changes: Changes::Far,
        chaos: crate::exec::Chaos { crash_span: 60, delay_span: 6, ..FullConfig::BASE.chaos },
        ..FullConfig::BASE
    };
}

/// Where its draws come from: `mix(seed ^ STREAM)`.
const STREAM: u64 = 0x6661_725f_636f_7079;

/// The bytes of entries a leader keeps in memory for a voter that is behind.
const MEMORY: u64 = 1 << 10;

/// A thread that saves nothing begins a save in one tick of so many.
pub(crate) const SAVE_IN: u32 = 12;

/// One flush in so many is a stall.
const STALL_IN: u32 = 40;

/// The ticks a stall takes at least.
const STALLS: u32 = 20;

/// How many files a server takes in at once (`healing-self.18`).
const AT_ONCE: u32 = 2;

/// A group of a table, by its id.
type Key = ([u8; 16], u16);

/// The group a message's head names.
fn key(h: &Head) -> Key {
    (h.group.resource, h.group.group)
}

/// A file on its way from `server`, on its Node's `link`.
#[derive(Debug)]
struct Goes {
    server: u32,
    link: u32,
    head: Head,
    file: Arc<File>,
    /// Where the next chunk begins, and how long each is.
    place: u64,
    chunk: u64,
    due: u32,
}

/// A file that comes to `server`.
#[derive(Debug)]
struct Comes {
    server: u32,
    link: u32,
    head: Head,
    index: u64,
    term: u64,
    size: u64,
    /// What came, and once whole the tick it is flushed at.
    bytes: Vec<u8>,
    whole: Option<u32>,
    /// Whether Node was given its head, and so will say what becomes of it.
    judged: bool,
}

/// The far copies of one seed.
#[derive(Debug, Default)]
pub(crate) struct Far {
    pub(crate) on: bool,
    rng: Rng,
    /// Each server's newest rows file of each group.
    pub(crate) newest: Vec<BTreeMap<Key, Arc<File>>>,
    goes: Vec<Goes>,
    comes: Vec<Comes>,
    /// What a Node took, with its copy's term and vote, until the restore
    /// that step asked reads it.
    taken: BTreeMap<(u32, Key), (Comes, (u64, u64))>,
}

impl Far {
    /// The far copies of `seed`.
    pub(crate) fn reset(&mut self, cfg: &FullConfig, seed: u64) {
        let on = cfg.changes == Changes::Far;
        let newest = (0..cfg.servers).map(|_| BTreeMap::new()).collect();
        *self = Far { on, rng: Rng::new(mix(seed ^ STREAM)), newest, ..Far::default() };
    }

    /// What a leader keeps in memory for a voter that is behind: little, as
    /// one of a busy group does of what its voters have yet to be given.
    pub(crate) fn memory_cap(&self, usual: u64) -> u64 {
        if self.on {
            MEMORY
        } else {
            usual
        }
    }

    /// The ticks a flush takes past its own: one in a while the disk stalls.
    pub(crate) fn stalls(&mut self) -> u32 {
        if self.on && self.rng.below(STALL_IN) == 0 {
            STALLS + self.rng.below(80)
        } else {
            0
        }
    }

    /// `file` is the newest of its group on `server`, if it is no older than
    /// the one that is: a save begun before the copy was replaced is older.
    pub(crate) fn names(&mut self, server: u32, file: Arc<File>, older: bool) -> bool {
        let all = &mut self.newest[ix(server)];
        let key = (file.group.resource, file.group.group);
        let names = older || all.get(&key).is_none_or(|n| n.index <= file.index);
        if names {
            all.insert(key, file);
        }
        names
    }
}

/// One `SNAPSHOT` in a frame of its own.
fn framed(head: Head, snapshot: Snapshot<'_>) -> Vec<u8> {
    const WRITES: &str = "full: a chunk fits its frame";
    let mut f = Vec::new();
    frame::begin(&mut f);
    raft_heal::put(&mut f, &Message { head, verb: Verb::Snapshot(snapshot) }).expect(WRITES);
    frame::seal(&mut f, frame::VERSION, &[]).expect(WRITES);
    f
}

impl FullWorld {
    /// A server's tick: its saves, the next chunk of each file it sends, and
    /// the head of each one come whole and flushed, to Node.
    pub(crate) fn far_tick(&mut self, server: u32, out: &mut Out<'_, Msg>) {
        if !self.far.on {
            return;
        }
        self.far_breaks(server);
        self.saves(server, out);
        let due = |g: &Goes| g.server == server && g.due <= out.now;
        let (due, rest) = core::mem::take(&mut self.far.goes).into_iter().partition(due);
        self.far.goes = rest;
        for g in due {
            self.far_goes(g, out);
        }
        let whole = |c: &&mut Comes| c.server == server && !c.judged && c.whole.is_some_and(|t| t <= out.now);
        let mut frames = Vec::new();
        for c in self.far.comes.iter_mut().filter(whole) {
            c.judged = true;
            let list = snapshot::head(&c.bytes).expect("monitor: far: a file that came whole reads").0;
            let first = SnapshotHead {
                index: c.index,
                term: c.term,
                voters: list.voters,
                learners: list.learners,
                size: c.size,
            };
            frames.push((
                c.link,
                framed(c.head, Snapshot::Chunk { first: Some(first), last: true, place: 0, bytes: &[] }),
            ));
        }
        for (link, f) in frames {
            self.hear_frame(server, link, f, out);
        }
    }

    /// While `server`'s disk stalls before the calm, its link to a leader
    /// breaks, in one tick of four in which an entry the leader applied is here and word of its
    /// commit is not: the rows the leader sends next may be of an entry this
    /// copy holds.
    fn far_breaks(&mut self, server: u32) {
        let stalls = self.store[ix(server)].lands().is_some_and(|t| t >= self.now + STALLS);
        if !stalls || self.now >= self.cfg.chaos.ticks {
            return;
        }
        let unheard = |(of, v): &(Key, kernel::CopyView)| {
            let leader = v.leader.filter(|l| *l != server)?;
            let to = self.views(leader, None).iter().find(|l| l.0 == *of)?.1.applied;
            (v.commit < to && self.store[ix(server)].written.get(of)?.entries.contains_key(&to)).then_some(leader)
        };
        let Some(leader) = self.views(server, None).iter().find_map(unheard) else { return };
        if self.far.rng.below(4) == 0 {
            let ends = |l: &Link, s: u32| l.ends.iter().any(|e| e.endpoint() == s);
            let between = self.links.iter().filter(|(_, l)| l.member && ends(l, server) && ends(l, leader));
            let between: Vec<u32> = between.map(|(wl, _)| *wl).collect();
            between.into_iter().for_each(|wl| self.break_link(wl));
            self.root.hit("links broken in a stall", 1);
        }
    }

    /// The next chunk of `g`, unless its link ended.
    fn far_goes(&mut self, mut g: Goes, out: &mut Out<'_, Msg>) {
        let Some(&wl) = self.servers[ix(g.server)].ends.get(&g.link) else {
            return self.root.hit("sends a link's end stopped", 1);
        };
        let file = Arc::clone(&g.file);
        let h = snapshot::head(&file.bytes).expect("monitor: far: a file sent reads").0;
        let rest = &file.bytes[ix64(OWN)..];
        let (voters, learners, size) = (h.voters, h.learners, len64(rest));
        let first = (g.place == 0).then_some(SnapshotHead { index: h.index, term: h.term, voters, learners, size });
        let to = size.min(g.place + g.chunk);
        let bytes = &rest[ix64(g.place)..ix64(to)];
        let chunk = Snapshot::Chunk { first, last: to == size, place: g.place, bytes };
        self.send_item(wl, g.server, Item::Frame(framed(g.head, chunk)), out);
        if to < size {
            (g.place, g.due) = (to, out.now + 1 + self.far.rng.below(4));
            self.far.goes.push(g);
        }
    }

    /// Takes a chunk of a file out of what came on `server`'s member link
    /// `link`, as `io` does before its router; false for any other frame,
    /// which goes on. The word that a file did not come ends its sending, and
    /// goes on to Node.
    pub(crate) fn far_hears(&mut self, server: u32, link: u32, bytes: &[u8], out: &mut Out<'_, Msg>) -> bool {
        let m = frame::messages(bytes).next().filter(|m| self.far.on && m.verb == frame::SNAPSHOT);
        let Some(m) = m.filter(|_| self.is_member(server, link)) else { return false };
        let m = raft_heal::read(m.verb, m.flags, m.body, MOST).expect("full: a chunk sent reads");
        let Verb::Snapshot(Snapshot::Chunk { first, last, place, bytes }) = m.verb else {
            self.far.goes.retain(|g| (g.server, g.link, key(&g.head)) != (server, link, key(&m.head)));
            return false;
        };
        let its = |c: &Comes| c.server == server && key(&c.head) == key(&m.head);
        if let Some(h) = first {
            let others = self.far.comes.iter().filter(|c| c.server == server && !its(c)).count();
            let had = self.far.comes.iter().position(its);
            let gives_way = |c: &Comes| !c.judged && (c.link == link || c.head.term < m.head.term);
            if others >= ix(AT_ONCE) || had.is_some_and(|k| !gives_way(&self.far.comes[k])) {
                self.root.hit("files refused", 1);
                self.far_lost(server, link, &m.head, out);
                return true;
            }
            if let Some(c) = had.map(|k| self.far.comes.remove(k)).filter(|c| c.link != link) {
                self.far_lost(server, c.link, &c.head, out);
            }
            let bytes = vec![0; ix64(OWN)];
            let (whole, judged) = (None, false);
            let (index, term, size) = (h.index, h.term, h.size);
            self.far.comes.push(Comes { server, link, head: m.head, index, term, size, bytes, whole, judged });
        }
        // Of one refused, or that gave way, the rest is passed over.
        let here = |c: &&mut Comes| its(c) && c.link == link && len64(&c.bytes) == OWN + place && c.whole.is_none();
        let Some(c) = self.far.comes.iter_mut().find(here) else { return true };
        c.bytes.extend_from_slice(bytes);
        if last {
            assert!(len64(&c.bytes) == OWN + c.size, "monitor: far: a file's last chunk ends it");
            // What it says of its own copy is not known before Node takes it.
            let mut own = Vec::new();
            snapshot::put_own(&mut own, &Header { epoch: 0, member: [0; 16] }, &Own { mark: 0, term: 0, vote: 0 });
            c.bytes[..ix64(OWN)].copy_from_slice(&own);
            c.whole = Some(out.now + self.far.rng.below(10));
            self.root.hit("files whole", 1);
        }
        true
    }

    /// Tells the sender of a file under `head`, on `link`, that it did not
    /// come.
    fn far_lost(&mut self, server: u32, link: u32, head: &Head, out: &mut Out<'_, Msg>) {
        if let Some(&wl) = self.servers[ix(server)].ends.get(&link) {
            let back = Head { from: head.to, to: head.from, ..*head };
            self.send_item(wl, server, Item::Frame(framed(back, Snapshot::Lost)), out);
        }
    }

    /// Node's words on saved rows, after a step of `server`.
    pub(crate) fn far_fills(&mut self, server: u32, fills: &mut Vec<Fill>, out: &mut Out<'_, Msg>) {
        for f in fills.drain(..) {
            match f {
                Fill::Send { link, head } => {
                    let file = self.far.newest.get(ix(server)).and_then(|n| n.get(&key(&head)));
                    let file = Arc::clone(file.expect("monitor: far: rows are sent that no save wrote"));
                    let chunk = (len64(&file.bytes) - OWN) / u64::from(1 + self.far.rng.below(6)) + 1;
                    self.far.goes.retain(|g| (g.server, g.link, key(&g.head)) != (server, link, key(&head)));
                    self.far.goes.push(Goes { server, link, head, file, place: 0, chunk, due: self.now });
                    self.root.hit("files sent", 1);
                }
                Fill::Drop { group } => {
                    let c = self.far_judged(server, group);
                    self.far_lost(server, c.link, &c.head, out);
                    self.root.hit("files dropped", 1);
                }
                Fill::Take { group, index, hard } => {
                    let c = self.far_judged(server, group);
                    assert_eq!(c.index, index, "monitor: far: Node takes the rows it judged");
                    self.far_filled(server, &c);
                    self.far.taken.insert((server, key(&c.head)), (c, hard));
                }
            }
        }
    }

    /// The file of `group` that Node judged.
    fn far_judged(&mut self, server: u32, group: Group) -> Comes {
        let its = |c: &Comes| c.judged && c.server == server && c.head.group == group;
        let k = self.far.comes.iter().position(its);
        self.far.comes.remove(k.expect("monitor: far: Node judges a file that came whole"))
    }

    /// Clause (9): `c` replaces a copy only with later rows, those of an entry
    /// some copy applied, and one its log does not hold.
    fn far_filled(&mut self, server: u32, c: &Comes) {
        let log = self.store[ix(server)].written.get(&key(&c.head));
        let commit = log.map_or(0, |l| l.hard.2);
        let held = log.and_then(|l| l.entries.get(&c.index)).map(|e| e.0);
        let applied = self.applied.get(&(key(&c.head), c.index));
        assert!(
            c.index > commit && applied == Some(&c.term) && held != Some(c.term),
            "monitor: far: server {server}'s copy of group {}, its commit {commit}, its entry there of term {held:?}, is \
             replaced by the rows at index {} of term {}, where a copy applied one of term {applied:?}",
            c.head.group.group,
            c.index,
            c.term
        );
        self.root.hit(if commit > 0 { "copies replaced" } else { "copies begun" }, 1);
    }

    /// What `c` holds, as the log view names it: each entry to its index, by
    /// a flushed row of a server that has it, which no crash takes away.
    fn far_view(&self, c: &Comes, (term, vote): (u64, u64)) -> GroupLog {
        let of = key(&c.head);
        let row = |index: u64, term: u64| {
            let logs = (0..self.cfg.servers).zip(&self.store);
            let has = logs.filter_map(|(s, d)| Some((s, *d.flushed.get(&of)?.entries.get(&index)?)));
            let (s, (_, chain)) =
                has.into_iter().find(|h| h.1 .0 == term).expect("full: an entry applied is on a disk, flushed");
            (term, if chain >> 48 == 0 { at(s, chain) } else { chain })
        };
        let applied = self.applied.range((of, 0)..=(of, c.index));
        let entries = applied.map(|(&(_, index), &term)| (index, row(index, term))).collect();
        GroupLog { entries, hard: (term, vote, c.index) }
    }

    /// What a restore of `server` loads, its lines read to `upto`: the newest
    /// rows file of each group it is of, into its thread's queue. What Node
    /// took is named first, its mark the last line before the restore. Gives
    /// each group's mark.
    pub(crate) fn far_loads(&mut self, server: u32, thread: u32, r: &Restore, upto: u64) -> Vec<(Group, u64)> {
        let mut marks = Vec::new();
        if !self.far.on {
            return marks;
        }
        let k = ix(server);
        for group in (0..2).filter(|g| r.group.is_none_or(|one| one == *g)) {
            let (of, group) = ((r.resource, group), Group { resource: r.resource, group });
            if let Some((c, hard)) = self.far.taken.remove(&(server, of)) {
                let log = self.far_view(&c, hard);
                let own = Own { mark: upto, term: hard.0, vote: hard.1 };
                let file = File::came(group, self.servers[k].life, own, (c.index, c.term), &c.bytes[ix64(OWN)..]);
                self.far.names(server, Arc::new(file), true);
                self.store[k].written.insert(of, log.clone());
                self.store[k].flushed.insert(of, log);
            }
            let Some(file) = self.far.newest[k].get(&of).cloned() else { continue };
            let rows = self.journals[k].rows_to(upto).expect("full: a restore's rows are all in the journal");
            let mut past = GroupLog::default();
            rows.iter().filter(|row| row.group == group && row.chain > file.mark).for_each(|row| past.take(row));
            file.holds(&self.store[k].written.entry(of).or_default().entries, &past.entries, server);
            let applied = r.applied[ix(u32::from(of.1))];
            self.servers[k].threads[ix(thread)].queue.extend(file.loads(applied));
            self.root.hit("loads", 1);
            self.gathered(server, &file, applied);
            marks.push((group, file.mark));
        }
        marks
    }

    /// The link `link` of `server` ended: no more comes on it.
    pub(crate) fn far_link_ends(&mut self, server: u32, link: u32) {
        let was = self.far.comes.len();
        self.far.comes.retain(|c| c.judged || (c.server, c.link) != (server, link));
        if self.far.comes.len() < was {
            self.root.hit("files a link's end stopped", 1);
        }
    }

    /// The savers, and what goes between them, as a run of `seed` begins.
    pub(crate) fn far_reset(&mut self, seed: u64) {
        self.saver.reset(self.cfg.servers, seed);
        self.far.reset(&self.cfg, seed);
    }

    /// A life of `server` ends: its save, what it sent, and what is not named.
    pub(crate) fn far_ends(&mut self, server: u32) {
        self.saver.ends(server);
        let whole = self.far.comes.iter().any(|c| c.server == server && c.whole.is_some());
        if whole || self.far.taken.keys().any(|t| t.0 == server) {
            self.root.hit("whole files a crash lost", 1);
        }
        self.far.goes.retain(|g| g.server != server);
        self.far.comes.retain(|c| c.server != server);
        self.far.taken.retain(|t, _| t.0 != server);
    }

    /// What the saved rows `server` has of table `id`'s home group say it
    /// holds, as `io` reads them: its first batch, or a copy with none.
    pub(crate) fn far_home(&self, server: u32, id: [u8; 16]) -> Option<Held> {
        let file = self.far.newest.get(ix(server))?.get(&(id, 0))?;
        let head = snapshot::head(&file.bytes).expect("monitor: far: saved rows read").0;
        Some(if head.offset > 0 { Held::First } else { Held::Copy })
    }
}

/// The hold a group of a server's own disk is saved under: none is above it.
pub(crate) const ALONE: Name = (0, 0);

/// The rows of a restore of `r` but those the saved rows loaded stand for.
pub(crate) fn past(r: &Restore, marks: &[(Group, u64)], row: &Row) -> bool {
    r.group.is_none_or(|group| row.group == Group { resource: r.resource, group })
        && !marks.iter().any(|m| m.0 == row.group && row.chain <= m.1)
}
