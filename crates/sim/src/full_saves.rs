//! Saved rows (spec/DISK.md 2.7, 5.1): the world's stand-in for `io`'s saver
//! and its read of a rows file, on a shared root beside its take
//! ([`crate::full_root`]), and on `far`, where each server has a disk of its
//! own ([`crate::full_far`]).
//!
//! A server saves a group of a table it holds from time to time, a few steps
//! a tick, and other inputs between them. The file is whole at once and is
//! named in the hold's `start` some ticks later, and its copy told so; a
//! kill, a hang, a loss or another server's take can come between. A copy
//! that holds nothing loads it, and is given the lines past its mark alone.
//!
//! **The monitor `root`, clause (6)**: the lines past a mark and the rows
//! hold what the whole log holds: each entry above the rows' index, and at
//! it the rows' own term.

use crate::exec::Out;
use crate::full::{FullWorld, In, Msg};
use crate::full_far::ALONE;
use crate::full_root::{Name, Range, Root, Table};
use crate::num::{ix, ix64, len64};
use crate::rng::{mix, Rng};
use alloc::collections::BTreeMap;
use alloc::sync::Arc;
use alloc::vec::Vec;
use kernel::saves::{Save, SaveHead, HEAD, ROWS, TABLES};
use kernel::snap::Tables;
use kernel::NodeIn;
use wire::file::Header;
use wire::snapshot::{self, Own, RowBlocks, Writer};
use wire::tape::Group;

/// A log's entries: each index's term, and its row.
type Entries = BTreeMap<u64, (u64, u64)>;

/// A group's saved rows: a whole file, as a `start` names it.
#[derive(Debug)]
pub(crate) struct File {
    pub(crate) group: Group,
    /// The hold it was saved under, the server start whose line its mark is,
    /// and the mark.
    pub(crate) hold: Name,
    start: u32,
    pub(crate) mark: u64,
    pub(crate) index: u64,
    term: u64,
    pub(crate) bytes: Vec<u8>,
}

/// A thread's save under way.
#[derive(Debug)]
struct Under {
    /// Its file, whose bytes are still written.
    file: File,
    writer: Option<Writer>,
}

/// A server's saves, for one life.
#[derive(Debug, Default)]
struct Saves {
    /// By the thread.
    under: Vec<(u32, Under)>,
    /// Those whole: the thread, the tick each is named at, and its file.
    whole: Vec<(u32, u32, Arc<File>)>,
}

/// Every server's saves.
#[derive(Debug, Default)]
pub(crate) struct Saver {
    rng: Rng,
    of: Vec<Saves>,
}

/// Where its draws come from: `mix(seed ^ STREAM)`.
const STREAM: u64 = 0x7361_7665_7368_6172;

impl Saver {
    pub(crate) fn reset(&mut self, servers: u32, seed: u64) {
        *self = Saver { rng: Rng::new(mix(seed ^ STREAM)), of: (0..servers).map(|_| Saves::default()).collect() };
    }

    /// A life of `server` ends: what it saved and did not name is nobody's.
    pub(crate) fn ends(&mut self, server: u32) {
        self.of[ix(server)] = Saves::default();
    }
}

/// Of `ranges`, in the order read, the lines past `file`'s mark: the rest of
/// the range it is in and all after it; every range when it is in none.
pub(crate) fn past(ranges: &[Range], file: &File) -> Vec<Range> {
    let marks = |r: &Range| r.start == file.start && (r.lo..=r.hi).contains(&file.mark);
    let Some(k) = ranges.iter().position(marks) else { return ranges.to_vec() };
    let mut past = ranges[k..].to_vec();
    past[0].lo = file.mark + 1;
    past
}

impl File {
    /// One sent here: `rest` is all but what it says of its own copy, which
    /// is `own`; `of` is its entry's index and term.
    pub(crate) fn came(group: Group, life: u32, own: Own, of: (u64, u64), rest: &[u8]) -> File {
        let mut bytes = Vec::new();
        snapshot::put_own(&mut bytes, &Header { epoch: u64::from(life) + 1, member: [0; 16] }, &own);
        bytes.extend_from_slice(rest);
        File { group, hold: ALONE, start: life, mark: own.mark, index: of.0, term: of.1, bytes }
    }

    /// Clause (6) of `root`: its rows and the lines past its mark hold what
    /// the whole log does.
    pub(crate) fn holds(&self, all: &Entries, some: &Entries, server: u32) {
        let above = |log: &Entries| -> Vec<_> { log.range(self.index + 1..).map(|(i, e)| (*i, *e)).collect() };
        assert!(
            all.get(&self.index).map_or(0, |e| e.0) == self.term && above(all) == above(some),
            "monitor: root: group {} of {:02x?}, loaded by server {server} at index {} of term {}: the lines past the \
             mark hold {:?}, and the log {:?}",
            self.group.group,
            self.group.resource,
            self.index,
            self.term,
            above(some),
            above(all)
        );
    }

    /// Its runs, as `io`'s cursor cuts them for a load: each one's part,
    /// where it begins and its bytes.
    fn runs(&self) -> [(u8, u64, Vec<u8>); 3] {
        const READS: &str = "monitor: root: a saved rows file reads";
        let (head, at) = snapshot::head(&self.bytes).expect(READS);
        let mut blocks = RowBlocks::new(&head);
        let (len, ended) = blocks.take(&self.bytes[ix64(at)..]).expect(READS);
        assert!(ended, "monitor: root: a saved rows file's rows end");
        let part = |from: u64, to: u64| self.bytes[ix64(from)..ix64(to)].to_vec();
        let end = at + len;
        snapshot::tables(&self.bytes[ix64(end)..], blocks.count()).expect(READS);
        [(HEAD, 0, part(0, at)), (ROWS, at, part(at, end)), (TABLES, end, part(end, len64(&self.bytes)))]
    }

    /// Its runs as a thread is given them for a copy that applied the entries
    /// to `applied`: of rows it has, the head alone.
    pub(crate) fn loads(&self, applied: u64) -> impl Iterator<Item = In> {
        let (group, file) = (self.group, (self.hold.0, u64::from(self.start) + 1, self.index));
        let runs = if self.index > applied { 3 } else { 1 };
        self.runs().into_iter().take(runs).map(move |(part, at, bytes)| In::Load { group, file, part, at, bytes })
    }
}

impl Root {
    /// `file` is named in its hold's `start`, while that hold's file stands,
    /// one above it or not; and only when its mark is one of the hold's own
    /// lines (`io`'s `Takes::saved`).
    pub(crate) fn names(&mut self, server: u32, file: Arc<File>) -> bool {
        let m = &self.mine[ix(server)];
        let of = m.of((file.group.resource, file.group.group)).expect("full: a table held has a name");
        let held = matches!(m.tables.get(&of), Some(Table::Held(hold)) if *hold == file.hold);
        let stands = self.folders.get_mut(&of).and_then(|f| f.holds.get_mut(&file.hold.0));
        let stands = stands.filter(|h| held && h.ino == file.hold.1).and_then(|h| h.stands.as_mut());
        let Some(s) = stands.filter(|s| file.mark >= s.own) else { return false };
        s.saved = Some(file);
        true
    }
}

impl FullWorld {
    /// The saves of `server`'s threads at a tick: a new one now and then, a
    /// few steps of each under way, and those whole named once their time
    /// has come.
    pub(crate) fn saves(&mut self, server: u32, out: &mut Out<'_, Msg>) {
        let k = ix(server);
        self.saves_named(server, out);
        for thread in 0..crate::num::len32(&self.servers[k].threads) {
            let mut under = self.saver.of[k].under.iter().any(|u| u.0 == thread);
            let mut begins = false;
            let often = if self.far.on { crate::full_far::SAVE_IN } else { 40 };
            if !under && self.saver.rng.below(often) == 0 {
                begins = self.saves_one(server, thread);
                under = begins;
            }
            let steps = if under { 1 + self.saver.rng.below(6) } else { 0 };
            for _ in 0..steps {
                let Some((_, u)) = self.saver.of[k].under.iter().find(|u| u.0 == thread) else { break };
                let group = u.file.group;
                self.node_step(server, thread, NodeIn::Save { group, begins }, 64, out);
                begins = false;
                let save =
                    self.servers[k].threads[ix(thread)].out.save.take().expect("full: a save's step says how it went");
                if !self.saved(server, thread, save, out.now) {
                    break;
                }
            }
        }
    }

    /// Begins the save of a group `thread` holds, one of a table held here:
    /// its mark is the durable mark now. False when it holds none.
    fn saves_one(&mut self, server: u32, thread: u32) -> bool {
        let k = ix(server);
        let s = &self.servers[k];
        let places = s.numbers.iter().filter_map(|(n, id)| Some((s.places.get(n)?, *id)));
        let all = places.flat_map(|(places, id)| (0u16..).zip(places).map(move |(g, t)| (*t, id, g)));
        let held = |of| if self.far.on { Some(ALONE) } else { self.root.held_by(server, of) };
        let of = all.filter_map(|(t, id, g)| Some((t, id, g, held((id, g))?)));
        let of: Vec<_> = of.filter(|o| o.0 == thread).collect();
        if of.is_empty() {
            return false;
        }
        let (_, resource, group, hold) = of[ix(self.saver.rng.below(crate::num::len32(&of)))];
        let start = if self.far.on { s.life } else { self.root.live[k] };
        let mark = self.store[k].durable();
        let file = File { group: Group { resource, group }, hold, start, mark, index: 0, term: 0, bytes: Vec::new() };
        self.saver.of[k].under.push((thread, Under { file, writer: None }));
        true
    }

    /// What a step of `thread`'s save gave, written into its file as `io`'s
    /// saver does; whether it goes on at once.
    fn saved(&mut self, server: u32, thread: u32, save: Save, now: u32) -> bool {
        let r = &mut self.root;
        let all = &mut self.saver.of[ix(server)];
        let at = all.under.iter().position(|u| u.0 == thread).expect("full: a save under way");
        let u = &mut all.under[at].1;
        match save {
            Save::Waits => {
                r.hit("saves that waited", 1);
                return false;
            }
            Save::Head(h) => {
                let SaveHead { index, term, offset, hard, config, cursor } = *h;
                (u.file.index, u.file.term) = (index, term);
                let head = snapshot::Head {
                    header: Header { epoch: u64::from(u.file.start) + 1, member: [0; 16] },
                    own: Own { mark: u.file.mark, term: hard.0, vote: hard.1 },
                    group: u.file.group,
                    index,
                    term,
                    offset,
                    voters: &config.voters,
                    learners: &config.learners,
                    config_at: config.at,
                    cursor: &cursor,
                };
                u.writer = Some(Writer::new(&mut u.file.bytes, &head));
            }
            Save::Rows(p) => {
                let w = u.writer.as_mut().expect("full: a save's head comes first");
                p.rows().for_each(|(r, x)| w.row(&mut u.file.bytes, &r, &x));
            }
            Save::Tables(t) => {
                let (_, u) = all.under.remove(at);
                self.saved_whole(server, thread, u, *t, now);
                return false;
            }
            Save::Gone => {
                all.under.remove(at);
                r.hit("saves gone", 1);
                return false;
            }
        }
        true
    }

    /// The file is whole, and its `start` names it some ticks from now.
    fn saved_whole(&mut self, server: u32, thread: u32, u: Under, t: Tables, now: u32) {
        let Under { mut file, writer } = u;
        let (seal, sealed) = t.end(writer.expect("full: a save's head comes first"), &mut file.bytes);
        file.bytes[ix64(seal)..][..sealed.len()].copy_from_slice(&sealed);
        if self.root.dials.late_mark {
            file.mark = self.store[ix(server)].durable();
        }
        let due = now + self.saver.rng.below(4) * self.saver.rng.below(20);
        self.saver.of[ix(server)].whole.push((thread, due, Arc::new(file)));
    }

    /// Each file whose time has come is its group's newest, and its thread
    /// told so, unless another server holds the group by now or its copy was
    /// replaced by later rows.
    fn saves_named(&mut self, server: u32, out: &mut Out<'_, Msg>) {
        let whole = &mut self.saver.of[ix(server)].whole;
        let (due, rest): (Vec<_>, Vec<_>) = core::mem::take(whole).into_iter().partition(|w| w.1 <= out.now);
        *whole = rest;
        for (thread, _, file) in due {
            let (group, index, term) = (file.group, file.index, file.term);
            let older = self.root.dials.older;
            let named = if self.far.on { self.far.names(server, file, older) } else { self.root.names(server, file) };
            self.root.hit(if named { "saves named" } else { "saves dropped" }, 1);
            if named {
                self.node_step(server, thread, NodeIn::Saved { group, index, term }, 64, out);
            }
        }
    }

    /// What restore `r` of its group `g` on `server` loads, when a `start`
    /// names saved rows: the file's runs, and the lines past its mark, the start's own to `upto`.
    pub(crate) fn root_loads(
        &mut self,
        server: u32,
        r: &kernel::Restore,
        g: u16,
        upto: u64,
    ) -> Option<(Vec<In>, Vec<u64>)> {
        let (key, applied) = ((r.resource, g), r.applied[ix(u32::from(g))]);
        let r = &self.root;
        let (_, stands) = r.standing(server, key)?;
        let file = Arc::clone(stands.saved.as_ref()?);
        let own = Range { start: r.live[ix(server)], lo: stands.own, hi: upto };
        let ranges: Vec<Range> = stands.ranges.iter().chain([&own]).copied().collect();
        let read = |ranges: &[Range]| {
            let mut rows = Vec::new();
            ranges.iter().for_each(|range| _ = r.lines(range, key, &self.journals, &mut rows));
            rows
        };
        let (whole, rows) = (read(&ranges), read(&past(&ranges, &file)));
        let (all, some) = (&self.root_log(server, &whole).entries, &self.root_log(server, &rows).entries);
        file.holds(all, some, server);
        self.root.hit("loads", 1);
        self.gathered(server, &file, applied);
        Some((file.loads(applied).collect(), rows))
    }

    /// The rows of `file`, given to a copy that applied the entries to
    /// `applied`, are read with no gather of their own. A copy past them
    /// loads the head alone, and its rows stay as they were gathered.
    pub(crate) fn gathered(&mut self, server: u32, file: &File, applied: u64) {
        if file.index <= applied {
            return;
        }
        let s = &mut self.servers[ix(server)];
        let numbers = s.numbers.iter().filter(|(_, id)| **id == file.group.resource);
        s.hub.gathered.extend(numbers.map(|(n, _)| ((*n, file.group.group), file.index)));
    }
}
