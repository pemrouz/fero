//! Saved rows on a shared root (spec/DISK.md 2.7, 5.1): the world's stand-in
//! for `io`'s saver and its read of a rows file, beside its take
//! ([`crate::full_root`]).
//!
//! A server saves a group of a table it holds from time to time, a few steps
//! a tick, and other inputs between them. The file is whole at once and is
//! named in the hold's `start` some ticks later, so a kill, a hang, a loss or
//! another server's take can come between. A copy that holds nothing loads
//! it, and is given the lines past its mark alone.
//!
//! **The monitor `root`, clause (6)**: the lines past a mark and the rows
//! hold what the whole log holds: each entry above the rows' index, and at
//! it the rows' own term.

use crate::exec::Out;
use crate::full::{FullWorld, In, Msg};
use crate::full_root::{Name, Range, Table};
use crate::num::{ix, ix64, len64};
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use kernel::saves::{Save, SaveHead, HEAD, ROWS, TABLES};
use kernel::snap::Tables;
use kernel::NodeIn;
use wire::file::Header;
use wire::snapshot::{self, Own, RowBlocks, Writer};
use wire::tape::Group;

/// A group's saved rows: a whole file, as a `start` names it.
#[derive(Debug)]
pub(crate) struct File {
    group: Group,
    /// The hold it was saved under, the server start whose line its mark is,
    /// and the mark.
    hold: Name,
    start: u32,
    mark: u64,
    pub(crate) index: u64,
    term: u64,
    bytes: Vec<u8>,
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
pub(crate) struct Saves {
    /// By the thread.
    under: Vec<(u32, Under)>,
    /// Those whole: the tick each is named at, its table and its file.
    whole: Vec<(u32, String, Arc<File>)>,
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

    /// Its runs as a thread is given them.
    pub(crate) fn loads(&self) -> impl Iterator<Item = In> {
        let (group, file) = (self.group, (self.hold.0, u64::from(self.start) + 1, self.index));
        self.runs().into_iter().map(move |(part, at, bytes)| In::Load { group, file, part, at, bytes })
    }
}

impl FullWorld {
    /// The saves of `server`'s threads at a tick: a new one now and then, a
    /// few steps of each under way, and those whole named once their time
    /// has come.
    pub(crate) fn root_saves(&mut self, server: u32, out: &mut Out<'_, Msg>) {
        let k = ix(server);
        self.root_names(server, out.now);
        for thread in 0..crate::num::len32(&self.servers[k].threads) {
            let mut under = self.root.mine[k].saves.under.iter().any(|u| u.0 == thread);
            let mut begins = false;
            if !under && self.root.saves.below(40) == 0 {
                begins = self.root_saves_one(server, thread);
                under = begins;
            }
            let steps = if under { 1 + self.root.saves.below(6) } else { 0 };
            for _ in 0..steps {
                let Some((_, u)) = self.root.mine[k].saves.under.iter().find(|u| u.0 == thread) else { break };
                let group = u.file.group;
                self.node_step(server, thread, NodeIn::Save { group, begins }, 64, out);
                begins = false;
                let save =
                    self.servers[k].threads[ix(thread)].out.save.take().expect("full: a save's step says how it went");
                if !self.root_saved(server, thread, save, out.now) {
                    break;
                }
            }
        }
    }

    /// Begins the save of a group `thread` holds, one of a table held here:
    /// its mark is the durable mark now. False when it holds none.
    fn root_saves_one(&mut self, server: u32, thread: u32) -> bool {
        let k = ix(server);
        let s = &self.servers[k];
        let m = &self.root.mine[k];
        let held = s.numbers.iter().filter_map(|(n, id)| {
            let Some(Table::Held(hold)) = m.tables.get(m.ids.get(id)?) else { return None };
            Some((s.places.get(n)?, *id, *hold))
        });
        let of = held.flat_map(|(places, id, hold)| (0u16..).zip(places).map(move |(g, t)| (*t, id, g, hold)));
        let of: Vec<_> = of.filter(|o| o.0 == thread).collect();
        if of.is_empty() {
            return false;
        }
        let (_, resource, group, hold) = of[ix(self.root.saves.below(crate::num::len32(&of)))];
        let (start, mark) = (self.root.live[k], self.store[k].durable());
        let file = File { group: Group { resource, group }, hold, start, mark, index: 0, term: 0, bytes: Vec::new() };
        self.root.mine[k].saves.under.push((thread, Under { file, writer: None }));
        true
    }

    /// What a step of `thread`'s save gave, written into its file as `io`'s
    /// saver does; whether it goes on at once.
    fn root_saved(&mut self, server: u32, thread: u32, save: Save, now: u32) -> bool {
        let r = &mut self.root;
        let all = &mut r.mine[ix(server)].saves;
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
                self.root_whole_file(server, u, *t, now);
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
    fn root_whole_file(&mut self, server: u32, u: Under, t: Tables, now: u32) {
        let Under { mut file, writer } = u;
        let (seal, sealed) = t.end(writer.expect("full: a save's head comes first"), &mut file.bytes);
        file.bytes[ix64(seal)..][..sealed.len()].copy_from_slice(&sealed);
        if self.root.dials.late_mark {
            file.mark = self.store[ix(server)].durable();
        }
        let r = &mut self.root;
        let due = now + r.saves.below(4) * r.saves.below(20);
        let m = &mut r.mine[ix(server)];
        let name = m.ids.get(&file.group.resource).cloned().expect("full: a table held has a name");
        m.saves.whole.push((due, name, Arc::new(file)));
    }

    /// Each file whose time has come is named in its hold's `start`, while
    /// that hold's file stands, one above it or not; and only when its mark
    /// is one of the hold's own lines (`io`'s `Takes::saved`).
    fn root_names(&mut self, server: u32, now: u32) {
        let r = &mut self.root;
        let m = &mut r.mine[ix(server)];
        let (due, rest): (Vec<_>, Vec<_>) = core::mem::take(&mut m.saves.whole).into_iter().partition(|w| w.0 <= now);
        m.saves.whole = rest;
        for (_, name, file) in due {
            let held = matches!(m.tables.get(&name), Some(Table::Held(hold)) if *hold == file.hold);
            let stands = r.folders.get_mut(&name).and_then(|f| f.holds.get_mut(&file.hold.0));
            let stands = stands.filter(|h| held && h.ino == file.hold.1).and_then(|h| h.stands.as_mut());
            let what = match stands.filter(|s| file.mark >= s.own) {
                Some(s) => {
                    let g = ix(u32::from(file.group.group));
                    s.saved[g] = Some(file);
                    "saves named"
                }
                None => "saves dropped",
            };
            *r.reach.entry(what).or_default() += 1;
        }
    }

    /// What a restore of `group` of table `id` on `server` loads, when a
    /// `start` names saved rows and the copy holds nothing: the file's runs,
    /// and the lines past its mark, the start's own to `upto`.
    pub(crate) fn root_loads(
        &mut self,
        server: u32,
        (id, group): ([u8; 16], u16),
        upto: u64,
    ) -> Option<(Vec<In>, Vec<u64>)> {
        let r = &self.root;
        let (name, stands) = r.standing(server, id)?;
        let file = Arc::clone(stands.saved[ix(u32::from(group))].as_ref()?);
        let own = Range { start: r.live[ix(server)], lo: stands.own, hi: upto };
        let ranges: Vec<Range> = stands.ranges.iter().chain([&own]).copied().collect();
        let read = |ranges: &[Range]| {
            let mut rows = [Vec::new(), Vec::new()];
            ranges.iter().for_each(|range| _ = r.lines(range, id, &self.journals, &mut rows));
            rows
        };
        let (whole, rows) = (read(&ranges), read(&past(&ranges, &file)));
        let g = ix(u32::from(group));
        let (all, some) = (&self.root_logs(server, &whole)[g].entries, &self.root_logs(server, &rows)[g].entries);
        let above = |log: &alloc::collections::BTreeMap<u64, (u64, u64)>| -> Vec<_> {
            log.range(file.index + 1..).map(|(i, e)| (*i, *e)).collect()
        };
        assert!(
            all.get(&file.index).map_or(0, |e| e.0) == file.term && above(all) == above(some),
            "monitor: root: {name}, group {group}, loaded by server {server} at index {} of term {}: the lines past \
             the mark hold {:?}, and the log {:?}",
            file.index,
            file.term,
            above(some),
            above(all)
        );
        let [a, b] = rows;
        self.root.hit("loads", 1);
        self.root_gathered(server, file.group, file.index);
        Some((file.loads().collect(), if group == 0 { a } else { b }))
    }

    /// The saved rows of `group`, at entry `index`, are read with no gather
    /// of their own.
    pub(crate) fn root_gathered(&mut self, server: u32, group: Group, index: u64) {
        let s = &mut self.servers[ix(server)];
        let numbers = s.numbers.iter().filter(|(_, id)| **id == group.resource);
        s.hub.gathered.extend(numbers.map(|(n, _)| ((*n, group.group), index)));
    }
}
