//! The followers of a shared root (spec/DISK.md 2.13, 5.1): a server whose
//! take waits for a live holder reads the holder's lines as they come, gives
//! them to its Nodes as a restore that goes on, and sends its own asks to the
//! holder on a link it dials. Only with several kernel threads, as `io`
//! follows.
//!
//! The world's stand-in for `io`'s `follow.rs`, in a small form of its own. A
//! server reads at one tick and looks at a later one, so a take, a write or a
//! kill comes between. The monitor `root` reads what a follower applied as it
//! does a holder's ([`crate::full_root`]), and a start that does not name a
//! follower's place is red at once.

use crate::exec::Out;
use crate::full::{FullWorld, In, Msg, ADDRESSES};
use crate::full_disk::{spread, PIECE};
use crate::full_root::{row_in, Mark, Name, Range, Root, Table};
use crate::full_saves::past;
use crate::num::{ix, len64};
use alloc::collections::BTreeSet;
use alloc::vec::Vec;
use kernel::Restore;
use rule::rule;
use wire::tape::{put_hand, Ends, Group, Hand};

/// One group a server follows.
#[derive(Debug)]
pub(crate) struct Follow {
    /// The thread that holds the group.
    thread: u32,
    restore: Restore,
    /// The hold it reads under, once it read the `start` written for it, and
    /// the holder's lines it has not read.
    hold: Option<(Name, Range)>,
    /// Whether the Node was given saved rows.
    loaded: bool,
    /// The number of the next row given.
    next: u64,
    /// The group's lines up to the last one given.
    pub(crate) lines: Vec<u64>,
    /// The lines read since the last look, and whether the Node was told
    /// that it has all there was.
    read: Vec<u64>,
    told: bool,
    /// Whether it is to be asked for again.
    over: bool,
    /// The tick of its next look and read.
    due: u32,
}

impl Root {
    /// The hold of `name` that a live start of another server has, and that
    /// server.
    fn followed(&self, name: &str, server: u32, now: u32) -> Option<(Name, u32)> {
        self.holder(name, server, now).ok()?;
        let (n, h) = self.folders.get(name)?.holds.last_key_value()?;
        let _ = h.stands.as_ref()?;
        Some(((*n, h.ino), self.starts[ix(h.start)].server))
    }

    /// The id of the table `name`, where `server` can follow it now.
    pub(crate) fn follows(&self, name: &str, server: u32, now: u32) -> Option<[u8; 16]> {
        let ((n, _), _) = self.followed(name, server, now)?;
        match self.folders[name].holds[&n].stands.as_ref()?.mark {
            Mark::Kept(id) => Some(id),
            _ => None,
        }
    }

    /// Whether `server` follows both groups of the table `id`, `name`, under
    /// its highest hold, and was given every line of them.
    fn follows_all(&self, server: u32, id: [u8; 16], name: &str) -> bool {
        let top = self.folders.get(name).and_then(|f| f.holds.last_key_value()).map(|(n, h)| (*n, h.ino));
        (0..2).all(|group| {
            let f = self.mine[ix(server)].follows.get(&Group { resource: id, group });
            let at = |f: &Follow| f.hold.filter(|h| Some(h.0) == top && h.1.lo > self.starts[ix(h.1.start)].written);
            f.is_some_and(|f| f.told && f.read.is_empty() && at(f).is_some())
        })
    }

    /// Whether `server` follows a group of a table deleted: it may apply what
    /// it was given of it before.
    pub(crate) fn outlives(&self, server: u32, (resource, group): ([u8; 16], u16)) -> bool {
        let Some(m) = self.mine.get(ix(server)) else { return false };
        m.follows.contains_key(&Group { resource, group })
            && m.ids.get(&resource).is_some_and(|n| self.deleted.contains_key(n))
    }

    /// The servers whose tables `server` follows.
    pub(crate) fn follows_of(&self, server: u32) -> BTreeSet<u32> {
        let m = self.mine.get(ix(server));
        let holds = m.into_iter().flat_map(|m| m.follows.values()).filter_map(|f| f.hold);
        holds.map(|(_, r)| self.starts[ix(r.start)].server).collect()
    }
}

impl FullWorld {
    /// Whether `server` follows both groups of `name` and knows committed
    /// all that its holder does.
    pub(crate) fn root_abreast(&self, server: u32, name: &str) -> bool {
        let id = self.id(name);
        let Some((_, holder)) = self.root.followed(name, server, self.now) else { return false };
        let same = |g| self.hard_commit(server, id, g) == self.hard_commit(holder, id, g);
        self.root.follows_all(server, id, name) && (0..2).all(same)
    }

    /// The restore `r` of `thread` is of a table another live server holds:
    /// it goes on from the holder's lines. The one before it, of a copy
    /// closed since, ends.
    pub(crate) fn root_follows(&mut self, server: u32, thread: u32, r: Restore, out: &mut Out<'_, Msg>) {
        let (group, due) = (r.named(), self.now);
        if let Some(mut f) = self.root.mine[ix(server)].follows.remove(&group) {
            self.root_gives(server, &mut f, Vec::new(), Ends::Last, out);
        }
        self.root.hit("followed", 1);
        let (lines, read) = (Vec::new(), Vec::new());
        let f = Follow {
            thread,
            restore: r,
            hold: None,
            loaded: false,
            next: 1,
            lines,
            read,
            told: false,
            over: false,
            due,
        };
        self.root.mine[ix(server)].follows.insert(group, f);
        self.root_follow(server, group, out);
    }

    /// The followers' part of a server's tick.
    pub(crate) fn root_reads_on(&mut self, server: u32, out: &mut Out<'_, Msg>) {
        for group in self.root.mine[ix(server)].follows.keys().copied().collect::<Vec<_>>() {
            self.root_follow(server, group, out);
        }
    }

    /// One turn of a group followed: its holder found, the lines that came
    /// since read, or what was read looked at and given. A take of its own
    /// that is done ends the restore with the lines after the last one given.
    fn root_follow(&mut self, server: u32, group: Group, out: &mut Out<'_, Msg>) {
        let m = &mut self.root.mine[ix(server)];
        let Some(mut f) = m.follows.remove(&group) else { return };
        let name = m.ids.get(&group.resource).cloned().unwrap_or_default();
        match m.tables.get(&name) {
            Some(Table::Taking(_)) if f.due > self.now => {}
            Some(Table::Taking(_)) => {
                let r = &mut self.root.rng;
                f.due = self.now + 1 + r.below(3) * r.below(10);
                match &mut f.hold {
                    None => self.root_stands(server, &name, &mut f),
                    Some((_, on)) if r.below(2) == 0 => {
                        let mut rows = [Vec::new(), Vec::new()];
                        let _ = self.root.lines(on, group.resource, &self.journals, &mut rows);
                        on.lo = on.lo.max(self.root.starts[ix(on.start)].written + 1);
                        f.read.append(&mut rows[ix(u32::from(group.group))]);
                    }
                    Some(_) => self.root_looks(server, &name, &mut f, out),
                }
            }
            Some(Table::Held(_)) => {
                if self.root_past(server, &name, &mut f) {
                    self.root.hit("taken by a follower", 1);
                    let rest = core::mem::take(&mut f.read);
                    return self.root_gives(server, &mut f, rest, Ends::Last, out);
                }
                f.over = true;
            }
            // Told that it is lost, as every thread that has it is.
            Some(Table::Broken) => f.over = true,
            _ => return self.root_gives(server, &mut f, Vec::new(), Ends::Last, out),
        }
        let over = f.over;
        self.root.mine[ix(server)].follows.insert(group, f);
        if over {
            self.root_over(server, &name, group.resource, out);
        }
    }

    /// `server` follows table `id`, `name`, no more: it is told lost, so it
    /// is asked for again, and its groups' restores end.
    fn root_over(&mut self, server: u32, name: &str, id: [u8; 16], out: &mut Out<'_, Msg>) {
        let address = self.root.holder(name, server, self.now).unwrap_or("");
        self.root_away(server, name, address);
        for group in 0..2 {
            if let Some(mut f) = self.root.mine[ix(server)].follows.remove(&Group { resource: id, group }) {
                self.root_gives(server, &mut f, Vec::new(), Ends::Last, out);
            }
        }
    }

    /// The look at the hold `f` read under, and what was read given.
    fn root_looks(&mut self, server: u32, name: &str, f: &mut Follow, out: &mut Out<'_, Msg>) {
        let Some((hold, _)) = f.hold else { return };
        let read = core::mem::take(&mut f.read);
        let stands = self.root.looks(name, hold);
        // `dir-lease.8`: lines are given once a look after the read says that
        // the hold stands. Off, they are given whatever it says.
        if !rule!("dir-lease.8/follow", stands, off = true) {
            self.root.hit("lines read under a hold that fell", len64(&read));
        } else if !read.is_empty() || !f.told && !f.lines.is_empty() {
            // A group with no line yet is told nothing, so a later holder's
            // saved rows can still go before its first.
            f.told = true;
            self.root_gives(server, f, read, Ends::Now, out);
        }
        if !stands {
            f.hold = None;
        }
    }

    /// Reads the `start` of `name`'s live holder: at first its saved rows,
    /// where the Node has none of the group's, then the lines after the last
    /// one given.
    fn root_stands(&mut self, server: u32, name: &str, f: &mut Follow) {
        let Some((hold, holder)) = self.root.followed(name, server, self.now) else { return };
        let t = &mut self.servers[ix(server)].threads[ix(f.thread)];
        let Some(resource) = t.node.resource(name, f.restore.named().group) else { return };
        let mut body = Vec::new();
        put_hand(&mut body, &Hand::Follows { resource, address: ADDRESSES[ix(holder)] });
        t.queue.push_back(In::Hand(body));
        if !self.root_past(server, name, f) {
            f.over = true;
            return;
        }
        let start = self.root.folders[name].holds[&hold.0].start;
        let on = Range { start, lo: self.root.starts[ix(start)].written + 1, hi: u64::MAX };
        (f.hold, f.told) = (Some((hold, on)), false);
    }

    /// Reads the lines of `f`'s group that the newest `start` of `name` names
    /// after the last one given; at first those its saved rows do not stand
    /// for, and these rows into the thread's queue. False when it is another
    /// table's or does not name that line, which only a deleted folder may
    /// bring about.
    fn root_past(&mut self, server: u32, name: &str, f: &mut Follow) -> bool {
        let group = f.restore.named();
        let g = ix(u32::from(group.group));
        let newest = self.root.newest(name, u64::MAX).filter(|(s, _)| s.mark.id() == Some(group.resource));
        let (saved, ranges) = newest.map(|(s, ranges)| (s.saved[g].clone(), ranges)).unwrap_or_default();
        let read = |ranges: &[Range]| {
            let mut rows = [Vec::new(), Vec::new()];
            ranges.iter().for_each(|r| _ = self.root.lines(r, group.resource, &self.journals, &mut rows));
            core::mem::take(&mut rows[g])
        };
        let mut lines = read(&ranges);
        let at = f.lines.last().map_or(Some(0), |place| Some(lines.iter().position(|c| c == place)? + 1));
        let Some(at) = at.filter(|_| !ranges.is_empty()) else {
            assert!(
                self.root.deleted.contains_key(name),
                "monitor: root: {name}: the newest start does not name line {:x?} of group {g}, which server {server} \
                 was given as it followed",
                f.lines.last()
            );
            return false;
        };
        let mut rest = lines.split_off(at);
        if let Some(file) = saved.filter(|_| f.lines.is_empty() && f.restore.anew && !f.loaded) {
            f.loaded = true;
            let past = read(&past(&ranges, &file)).len();
            lines = core::mem::take(&mut rest);
            rest = lines.split_off(lines.len() - past);
            self.servers[ix(server)].threads[ix(f.thread)].queue.extend(file.loads());
            self.root.hit("followers' loads", 1);
            self.root_gathered(server, group, file.index);
        }
        // Saved rows may be later than the last line they stand for, so the
        // copy's log is all that was read.
        let [log, _] = self.root_logs(server, &[lines.iter().chain(&rest).copied().collect(), Vec::new()]);
        self.store[ix(server)].written.insert((group.resource, group.group), log);
        (f.lines, f.read) = (lines, rest);
        true
    }

    /// Gives `rows` as the next pieces of `f`'s restore, the last saying
    /// `end`.
    fn root_gives(&mut self, server: u32, f: &mut Follow, rows: Vec<u64>, end: Ends, out: &mut Out<'_, Msg>) {
        let group = f.restore.named();
        let log = self.store[ix(server)].written.entry((group.resource, group.group)).or_default();
        let given: Vec<kernel::Row> = (f.next..)
            .zip(&rows)
            .map(|(n, &c)| {
                let (j, chain) = row_in(&self.journals, server, c);
                let row = j.node_row(chain).expect("full: a row read is in its journal");
                log.take(&kernel::Row { chain: c, ..row.clone() });
                kernel::Row { chain: n, ..row }
            })
            .collect();
        let first = f.next;
        f.next += len64(&given);
        f.lines.extend(rows);
        let mut pieces = spread(given, PIECE, first, f.next - 1);
        if let Some(p) = pieces.last_mut() {
            p.end = end;
        }
        self.restored(server, f.thread, (&f.restore, f.next - 1), pieces, out);
    }
}
