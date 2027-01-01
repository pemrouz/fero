//! A root shared by several servers (spec/DISK.md 5.1): `shared-root`, and
//! `root-gone`, where `data/` or one table's folder is deleted under them.
//!
//! The world's stand-in for `io`'s take, look and let go (DISK 2.3 to 2.6),
//! in a small form of its own: what a server hands Node is what `io` hands
//! it. Each server keeps the journal it has in every configuration
//! ([`crate::full_journal::Journal`]), its chain numbers going on over its
//! lives, so a row has one name on the root, its server and chain number
//! ([`at`]). A server start ([`Start`]) says how far its lines reached its
//! file and were flushed; a group ([`Of`]) has a folder ([`Folder`]) with
//! numbered holds, each with the `start` written for it; a server ([`Mine`])
//! goes through a table's take by steps ([`Step`]), one a tick or later. Which
//! server takes a free group, and how one moves from a live holder, is
//! [`crate::full_share`]'s.
//!
//! **The monitor `root`** (DISK 5.1) reads three things kept apart from what
//! the stand-in's rules read: each hold's true span of lines
//! ([`Folder::spans`]), the entries the newest `start` names
//! ([`Folder::named`]), and every entry any copy applied
//! (`FullWorld::applied`).
//!
//! Every draw here is the root's own stream's, so no other configuration
//! draws or hashes otherwise; in those [`Root::on`] is false and nothing
//! here runs.

use crate::exec::Out;
use crate::full::{FullConfig, FullWorld, In, Msg, ADDRESSES};
use crate::full_directory::EXTRA;
use crate::full_disk::{spread, GroupLog, PIECE};
use crate::full_follow::Follow;
use crate::full_journal::Journal;
use crate::full_machines::Changes;
use crate::full_saves::{File, Saves};
use crate::full_share::Evens;
use crate::num::{ix, ix64, len32, len64};
use crate::rng::{mix, Rng};
use alloc::collections::btree_map::Entry;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use kernel::found::{Dir, Held as Home};
use kernel::opens::{StoreAsk, CREATE, GIVE, KEEP, LOOK, WRITE};
use kernel::Back;
use rule::rule;
use wire::tape::{put_hand, Group, Hand};

impl FullConfig {
    /// `shared-root` (spec/DISK.md 5.1): three servers of one computer on
    /// one root, `base`'s chaos, its crashes kills and clean stops, with
    /// servers that hang and crashes of the computer.
    pub const SHARED_ROOT: FullConfig =
        FullConfig { name: "shared-root", scripted: false, e01: true, changes: Changes::Shared, ..FullConfig::BASE };

    /// `root-gone`: `shared-root`, with `data/` or one table's folder
    /// deleted under live servers.
    pub const ROOT_GONE: FullConfig =
        FullConfig { name: "root-gone", changes: Changes::SharedGone, ..FullConfig::SHARED_ROOT };
}

/// Where the root's draws come from: `mix(seed ^ STREAM)`.
const STREAM: u64 = 0x726f_6f74_7368_6172;

/// Where its saves' draws come from, a stream of their own.
const SAVES: u64 = 0x7361_7665_7368_6172;

/// How long a server's record goes untouched before it is hung, in ticks.
pub(crate) const LEASE: u32 = 20;

/// A table's group: the table's name, and the group's number.
pub(crate) type Of = (String, u16);

/// Group `g` of `name`.
pub(crate) fn of(name: &str, g: u16) -> Of {
    (String::from(name), g)
}

/// A row's name on the root: its server and its chain number there. A chain
/// number alone is the reading server's own.
const fn at(server: u32, chain: u64) -> u64 {
    ((server as u64 + 1) << 48) | chain
}

/// The row that `chain` names in `server`'s logs: its journal, and its chain
/// number there.
pub(crate) fn row_in(journals: &[Journal], server: u32, chain: u64) -> (&Journal, u64) {
    let of = (chain >> 48).checked_sub(1).map_or(ix(server), ix64);
    (&journals[of], chain & ((1 << 48) - 1))
}

/// One server start.
#[derive(Debug)]
pub(crate) struct Start {
    pub(crate) server: u32,
    /// The last chain number in its file, and the last one flushed.
    pub(crate) written: u64,
    flushed: u64,
    /// The `data/` its log is in.
    pub(crate) data: u32,
    pub(crate) up: bool,
    /// The tick its record was last touched at; none once deleted.
    pub(crate) touched: Option<u32>,
}

/// Rows of a server start that count for a group: chain numbers `lo` to
/// `hi`, `u64::MAX` for a holder's own, to where they stop.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Range {
    pub(crate) start: u32,
    pub(crate) lo: u64,
    pub(crate) hi: u64,
}

/// A table's id as its `start` marks it (DISK 2.9).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Mark {
    #[default]
    None,
    Candidate([u8; 16]),
    Kept([u8; 16]),
}

impl Mark {
    pub(crate) fn id(self) -> Option<[u8; 16]> {
        match self {
            Mark::None => None,
            Mark::Candidate(id) | Mark::Kept(id) => Some(id),
        }
    }
}

/// What a hold's `start` says: the older ranges, where its own lines begin,
/// the table's mark, the group's saved rows, and whether it is flushed.
#[derive(Debug)]
pub(crate) struct Stands {
    pub(crate) ranges: Vec<Range>,
    pub(crate) own: u64,
    pub(crate) mark: Mark,
    pub(crate) saved: Option<Arc<File>>,
    flushed: bool,
}

/// One hold file: its inode, its server start, where its lines stop once
/// let go, and its `start`, once written.
#[derive(Debug)]
pub(crate) struct Hold {
    pub(crate) ino: u64,
    pub(crate) start: u32,
    pub(crate) upto: Option<u64>,
    pub(crate) stands: Option<Stands>,
}

/// A group's folder: its inode, and its holds.
#[derive(Debug, Default)]
pub(crate) struct Folder {
    ino: u64,
    pub(crate) holds: BTreeMap<u64, Hold>,
    /// For the monitor: each written `start`'s true lines: its hold, its
    /// server start, its first chain number, and the last one the `start`
    /// of a hold above could read.
    spans: Vec<(Name, u32, u64, u64)>,
    /// For the monitor: each entry the newest written `start` names, by
    /// its index, its term; and that `start`'s hold.
    named: BTreeMap<u64, u64>,
    newest: u64,
}

/// The step a take makes next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Step {
    /// Judge the highest hold of each group that waits.
    Judge,
    /// Make the hold of the free group at this place.
    Make(u32),
    /// List each folder again.
    List,
    /// Read, and write each `start`.
    Read,
    /// Look, delete the old holds, and hold the groups.
    Look,
}

/// A hold as its holder names it: its number and its inode.
pub(crate) type Name = (u64, u64);

/// A group a take found free.
#[derive(Clone, Copy, Debug)]
struct Made {
    group: u16,
    /// The folder it opened to judge, by its inode, and its hold there, with
    /// no inode until it is made.
    folder: u64,
    hold: Name,
    /// How the holder before went, by its name in [`Reach`].
    from: &'static str,
}

/// A table's take under way: of each of its groups that waits, as `io`'s
/// thread a table does.
#[derive(Clone, Debug)]
pub(crate) struct Take {
    /// The next step, and its tick.
    step: Step,
    due: u32,
    made: Vec<Made>,
    /// Where this start's own lines begin, as the rule gives it, and truly.
    own: (u64, u64),
}

/// A group as a server has it: waited for, with the live holder its take
/// waits for; held, or lost, the hold it had; or broken for the server's
/// life, its folder deleted under a root that held it (DISK 2.3).
#[derive(Clone, Copy, Debug)]
pub(crate) enum Table {
    Taking(Option<&'static str>),
    Held(Name),
    Lost(Name),
    Broken,
}

/// What a read of a group finds: its table's mark, the ranges that held a row
/// of it, its rows in the order read, and its saved rows.
type Found = (Mark, Vec<Range>, Vec<u64>, Option<Arc<File>>);

/// A store ask that waits (`io`'s store thread): the thread, the group it is
/// of, the chain number its flush must reach, the ask, and the holder it was
/// told.
#[derive(Debug)]
struct Asking {
    thread: u32,
    group: u16,
    upto: u64,
    ask: StoreAsk,
    told: Option<&'static str>,
}

/// One server's side of the root, for one life.
#[derive(Debug, Default)]
pub(crate) struct Mine {
    pub(crate) tables: BTreeMap<Of, Table>,
    /// The takes under way, by their tables.
    takes: BTreeMap<String, Take>,
    /// Each table's id this start knows, and its name.
    pub(crate) ids: BTreeMap<[u8; 16], String>,
    asks: Vec<Asking>,
    /// The restores that wait for a take: the thread, the chain number its
    /// rows go to, and the restore.
    reads: Vec<(u32, u64, kernel::Restore)>,
    /// The groups with a row in a step that asked a flush: since the last
    /// flush started, and those the flush under way covers.
    due: [BTreeSet<Group>; 2],
    /// The threads whose fresh reads wait for a look.
    readers: Vec<u32>,
    /// The tick it hangs until, and what came to it meanwhile; whether it
    /// woke with lines no flush covered, until its next look.
    hangs: u32,
    kept: Vec<(u32, u32, Msg)>,
    late: bool,
    /// With `dir-lease.2` off, what each take read before its hold.
    early: BTreeMap<Of, Found>,
    /// `data/` went: the process stops, as of the next tick.
    shut: bool,
    pub(crate) saves: Saves,
    /// The groups it follows ([`crate::full_follow`]).
    pub(crate) follows: BTreeMap<Group, Follow>,
    pub(crate) evens: Evens,
}

/// A fault a seed plans.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fault {
    /// This server hangs, for so many ticks.
    Hang(u32, u32),
    /// The computer crashes.
    Crash,
    /// `data/` is deleted, or this table's folder.
    Delete(Option<&'static str>),
}

/// How often a seed reached each case (DISK 5.1, *Reach*), by its name.
pub type Reach = BTreeMap<&'static str, u64>;

/// The world's own dials on a shared root (DISK 5.1).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Dials {
    /// A plant: the mark handed before the loss.
    pub mark_first: bool,
    /// A plant: the holder's address never told.
    pub untold: bool,
    /// A plant: a save's mark as its file is whole, not as it began.
    pub late_mark: bool,
    /// A plant: nobody asks a live holder for a group.
    pub unasked: bool,
}

/// The root of one seed.
#[derive(Debug, Default)]
pub(crate) struct Root {
    /// Whether the configuration's servers share one.
    pub(crate) on: bool,
    /// Whether each group is held by itself, as where it has a thread of its
    /// own; else a table is held whole.
    pub(crate) apart: bool,
    pub(crate) rng: Rng,
    /// The saves' draws ([`crate::full_saves`]).
    pub(crate) saves: Rng,
    pub(crate) starts: Vec<Start>,
    /// Each server's start, its last the live one.
    pub(crate) live: Vec<u32>,
    pub(crate) mine: Vec<Mine>,
    pub(crate) folders: BTreeMap<Of, Folder>,
    /// The tables `data/#held/` names (DISK 2.9).
    noted: BTreeSet<String>,
    /// How many times `data/` was made, and the last inode given.
    pub(crate) data: u32,
    ino: u64,
    plan: Vec<(u32, Fault)>,
    /// The tick the plan was last read at, the servers that go down in it,
    /// and whether the computer crashes in it.
    asked: Option<u32>,
    falls: Vec<(u32, u32)>,
    dark: bool,
    /// The last tick each table was deleted at, for the writes let off.
    pub(crate) deleted: BTreeMap<String, u32>,
    pub(crate) reach: Reach,
    pub(crate) dials: Dials,
}

/// How a server's life ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum End {
    Killed,
    Stopped,
    Dark,
}

impl Table {
    /// Who a restore of a group not held here is told of, answered with no
    /// row, as `io`'s reader does (DISK 2.10): the live holder its take waits
    /// for, or nobody for a broken one.
    fn away(&self) -> Option<&'static str> {
        match self {
            Table::Taking(holder) => *holder,
            Table::Broken => Some(""),
            _ => None,
        }
    }
}

impl Mine {
    /// Starts the take of `name`'s groups but those wanted already.
    fn want(&mut self, name: &str, now: u32) {
        for g in 0..2 {
            self.tables.entry(of(name, g)).or_insert(Table::Taking(None));
        }
        let first = Take { step: Step::Judge, due: now, made: Vec::new(), own: (0, 0) };
        self.takes.entry(String::from(name)).or_insert(first);
    }

    /// The name of the table of id `id`, and its `group`, if this start knows
    /// it.
    pub(crate) fn of(&self, (id, group): ([u8; 16], u16)) -> Option<Of> {
        Some((self.ids.get(&id)?.clone(), group))
    }
}

impl Root {
    /// Whether the folder `server`'s life began in was deleted whole.
    pub(crate) fn gone(&self, server: u32) -> bool {
        self.on && self.starts[ix(self.live[ix(server)])].data != self.data
    }

    /// Whether table `name`'s folder was deleted, and not `data/` whole: the
    /// root still knows the table, and refuses it (DISK 2.3).
    pub(crate) fn cut(&self, name: &str) -> bool {
        self.data == 0 && self.deleted.contains_key(name)
    }

    /// The root of `seed`, its faults planned; the dials stay.
    pub(crate) fn reset(&mut self, cfg: &FullConfig, apart: bool, seed: u64) {
        let on = cfg.changes.shared();
        *self = Root { on, apart, dials: self.dials, ..Root::default() };
        if !on {
            return;
        }
        self.rng = Rng::new(mix(seed ^ STREAM));
        self.saves = Rng::new(mix(seed ^ SAVES));
        self.mine.resize_with(ix(cfg.servers), Mine::default);
        self.live = vec![0; ix(cfg.servers)];
        let r = &mut self.rng;
        for s in 0..cfg.servers {
            for _ in 0..r.below(3) {
                self.plan.push((20 + r.below(360), Fault::Hang(s, 5 + r.below(80))));
            }
        }
        if r.chance(500) {
            self.plan.push((100 + r.below(200), Fault::Crash));
        }
        if cfg.changes == Changes::SharedGone {
            let what = if r.chance(500) { None } else { Some(cfg.resources[ix(r.below(2))]) };
            self.plan.push((100 + r.below(200), Fault::Delete(what)));
        }
    }

    /// The groups of a table that are taken and lost with group `g`.
    fn with_it(&self, g: u16) -> Vec<u16> {
        if self.apart {
            vec![g]
        } else {
            vec![0, 1]
        }
    }

    /// The table `name` is marked `mark` in the `start` of each group that
    /// `server` holds.
    fn marks(&mut self, server: u32, name: &str, mark: Mark) {
        for its in [of(name, 0), of(name, 1)] {
            let Some(&Table::Held(hold)) = self.mine[ix(server)].tables.get(&its) else { continue };
            let h = self.folders.get_mut(&its).and_then(|f| f.holds.get_mut(&hold.0)).filter(|h| h.ino == hold.1);
            if let Some(s) = h.and_then(|h| h.stands.as_mut()) {
                s.mark = mark;
            }
        }
    }

    /// `server` takes group `its` again, lost or given.
    fn retake(&mut self, server: u32, its: &Of, now: u32) {
        let again = self.with_it(its.1).into_iter().map(|g| (of(&its.0, g), Table::Taking(None)));
        let m = &mut self.mine[ix(server)];
        m.tables.extend(again);
        m.want(&its.0, now);
    }

    /// `server` lost group `its`.
    fn loses(&mut self, server: u32, its: &Of) {
        for g in self.with_it(its.1) {
            if let Some(t) = self.mine[ix(server)].tables.get_mut(&of(&its.0, g)) {
                if let Table::Held(hold) = *t {
                    *t = Table::Lost(hold);
                }
            }
        }
    }

    /// The look (DISK 2.5): whether hold `n` of `of` has no hold one above
    /// it, and is still this file.
    pub(crate) fn looks(&self, of: &Of, (n, ino): Name) -> bool {
        let Some(f) = self.folders.get(of) else { return false };
        !f.holds.contains_key(&(n + 1)) && f.holds.get(&n).is_some_and(|h| h.ino == ino)
    }

    /// The group `key` that `server` holds, and its `start`.
    pub(crate) fn standing(&self, server: u32, key: ([u8; 16], u16)) -> Option<(Of, &Stands)> {
        let m = &self.mine[ix(server)];
        let of = m.of(key)?;
        let Some(Table::Held(hold)) = m.tables.get(&of) else { return None };
        let h = self.folders.get(&of)?.holds.get(&hold.0).filter(|h| h.ino == hold.1)?;
        Some((of, h.stands.as_ref()?))
    }

    /// The highest hold of `of`, 0 for none.
    fn top(&self, of: &Of) -> u64 {
        self.folders.get(of).and_then(|f| f.holds.last_key_value()).map_or(0, |h| *h.0)
    }

    /// The address of the live server that holds `of` by its highest hold,
    /// another than `server`'s start, at tick `now`; and how its holder
    /// went, by its name in [`Reach`], when none is live.
    pub(crate) fn holder(&self, of: &Of, server: u32, now: u32) -> Result<&'static str, &'static str> {
        let Some((_, h)) = self.folders.get(of).and_then(|f| f.holds.last_key_value()) else {
            return Err("taken new");
        };
        let s = &self.starts[ix(h.start)];
        match s.touched {
            _ if h.upto.is_some() => Err("taken let go"),
            None => Err("taken killed"),
            Some(_) if !s.up || self.live[ix(server)] == h.start => Err("taken killed"),
            Some(t) if now - t >= LEASE => Err("taken hung"),
            Some(_) => Ok(ADDRESSES[ix(s.server)]),
        }
    }

    /// The newest `start` of `of` at or below hold `top`, and the ranges it
    /// counts, its holder's own lines last.
    pub(crate) fn newest(&self, of: &Of, top: u64) -> Option<(&Stands, Vec<Range>)> {
        let holds = self.folders.get(of)?.holds.range(..=top).rev();
        let (h, s) = holds.filter_map(|(_, h)| Some((h, h.stands.as_ref()?))).next()?;
        let own = Range { start: h.start, lo: s.own, hi: h.upto.unwrap_or(u64::MAX) };
        Some((s, s.ranges.iter().chain([&own]).copied().collect()))
    }

    /// The mark of the table `name`, which its group 0's newest `start` says
    /// (DISK 2.14).
    pub(crate) fn mark(&self, name: &str) -> Mark {
        self.newest(&of(name, 0), u64::MAX).map_or(Mark::None, |(s, _)| s.mark)
    }

    /// The rows of `of` that a reader finds below hold `top` (DISK 2.3 step
    /// 2, 2.11), in the order read, with the table's mark, the ranges that
    /// held any and the saved rows.
    fn read(&self, of: &Of, top: u64, journals: &[Journal]) -> Found {
        let (mut named, mut rows) = (Vec::new(), Vec::new());
        let Some((s, ranges)) = self.newest(of, top) else { return (self.mark(&of.0), named, rows, None) };
        let mark = if of.1 == 0 { s.mark } else { self.mark(&of.0) };
        let Some(id) = mark.id() else { return (mark, named, rows, None) };
        for r in &ranges {
            let last = self.lines(r, (id, of.1), journals, &mut rows);
            named.extend(last.map(|hi| Range { hi, ..*r }));
        }
        (mark, named, rows, s.saved.clone())
    }

    /// The rows of a group that range `r` counts, put after `rows`; the last
    /// one's chain number, if any.
    pub(crate) fn lines(
        &self,
        r: &Range,
        (resource, group): ([u8; 16], u16),
        journals: &[Journal],
        rows: &mut Vec<u64>,
    ) -> Option<u64> {
        let s = &self.starts[ix(r.start)];
        if s.data != self.data {
            return None;
        }
        // `dir-lease.17`: a range says exactly which rows count. Off, a
        // start's lines are read to their end.
        let hi = rule!("dir-lease.17", r.hi, off = u64::MAX).min(s.written);
        let of = Group { resource, group };
        let its = (r.lo..=hi).filter(|&chain| journals[ix(s.server)].group_of(chain) == Some(of));
        let had = rows.len();
        rows.extend(its.map(|chain| at(s.server, chain)));
        rows[had..].last().map(|c| c & ((1 << 48) - 1))
    }

    /// The seed reached case `what`, `n` times.
    pub(crate) fn hit(&mut self, what: &'static str, n: u64) {
        *self.reach.entry(what).or_default() += n;
    }

    /// The delay before a take's next step: 0 to 3 ticks.
    fn next(&mut self, now: u32) -> u32 {
        now + 1 + self.rng.below(4)
    }

    /// Whether `server`'s copy of group `key` stands on a hold of a folder
    /// deleted since: no monitor reads it, until its look stops it.
    pub(crate) fn stale(&self, server: u32, key: ([u8; 16], u16)) -> bool {
        let Some(m) = self.mine.get(ix(server)) else { return false };
        let Some(of) = m.of(key) else { return false };
        let Some(Table::Held(hold) | Table::Lost(hold)) = m.tables.get(&of) else { return false };
        !self.folders.get(&of).is_some_and(|f| f.spans.iter().any(|s| s.0 == *hold))
    }

    /// Whether `server` holds group `key`, by its own word and the root's.
    pub(crate) fn held(&self, server: u32, key: ([u8; 16], u16)) -> bool {
        let Some(m) = self.mine.get(ix(server)).filter(|_| self.on) else { return true };
        let Some(of) = m.of(key) else { return false };
        matches!(m.tables.get(&of), Some(Table::Held(hold)) if self.looks(&of, *hold))
    }

    /// Whether `server` does nothing at tick `now`: it hangs, or its
    /// process stopped.
    pub(crate) fn idle(&self, server: u32, now: u32) -> bool {
        self.mine.get(ix(server)).is_some_and(|m| m.shut || m.hangs > now)
    }

    /// A step of `server` with store asks `asks`: the refusals of a judge and
    /// the answers `unknown` ([`crate::full_monitor::Monitor::refusals`]) before it and after.
    pub(crate) fn refused(&mut self, server: u32, asks: &[StoreAsk], was: [u64; 2], now: [u64; 2]) {
        // Clause (8): no ask is cut off as its group is given.
        assert!(
            was[1] == now[1] || asks.iter().all(|a| a.form != GIVE),
            "monitor: root: server {server} answers an ask `unknown` as it gives a group"
        );
        let n = now[0] - was[0];
        let Some(m) = self.mine.get(ix(server)).filter(|_| n > 0) else { return };
        if m.tables.iter().any(|(of, t)| matches!(t, Table::Held(h) if !self.looks(of, *h))) {
            self.hit("late refusals", n);
        }
    }

    /// Whether a write of `name` made at tick `made` may be lost: the table
    /// was deleted after.
    pub(crate) fn let_off(&self, name: &str, made: u32) -> bool {
        self.deleted.get(name).is_some_and(|&t| made <= t)
    }
}

impl FullWorld {
    /// A life of `server` on a shared root: its server start, its record
    /// written; the tables it knows at boot, but those another live server
    /// holds (DISK 2.10). Gives its first chain number.
    pub(crate) fn root_starts(&mut self, server: u32, now: u32) -> u64 {
        self.now = now;
        let first = self.journals[ix(server)].next();
        self.store[ix(server)].begin(first);
        let r = &mut self.root;
        r.live[ix(server)] = len32(&r.starts);
        let (data, touched) = (r.data, Some(now));
        r.starts.push(Start { server, written: first - 1, flushed: first - 1, data, up: true, touched });
        r.mine[ix(server)] = Mine::default();
        let ids = self.root_ids(server).into_iter().filter_map(|(name, dir, _)| match dir {
            Dir::Candidate(id) | Dir::Id(id) => Some((id, name)),
            Dir::Nothing => None,
        });
        self.root.mine[ix(server)].ids = ids.collect();
        first
    }

    /// The ids a life of `server` knows at boot, by name.
    pub(crate) fn root_ids(&self, server: u32) -> Vec<(String, Dir, Home)> {
        let r = &self.root;
        // The id is group 0's to say.
        let known = r.folders.iter().filter(|(of, _)| of.1 == 0 && r.holder(of, server, self.now).is_err());
        known
            .filter_map(|((name, _), f)| {
                let s = f.holds.values().rev().find_map(|h| h.stands.as_ref())?;
                let dir = match s.mark {
                    Mark::None => return None,
                    Mark::Candidate(id) => Dir::Candidate(id),
                    Mark::Kept(id) => Dir::Id(id),
                };
                Some((name.clone(), dir, Home::Nothing))
            })
            .collect()
    }

    /// The servers that go down at tick `now` by the root's own faults, one
    /// a call, each with the tick it is down until: the plan's crash of the
    /// computer, and a server whose `data/` went. A deletion is done here
    /// too.
    pub(crate) fn root_falls(&mut self, now: u32) -> Option<(u32, u32)> {
        if !self.root.on {
            return None;
        }
        if self.root.asked != Some(now) {
            self.root.asked = Some(now);
            let c = self.cfg.chaos;
            let down = |r: &mut Root, s| r.falls.push((s, now + c.crash_min + r.rng.below(c.crash_span)));
            for s in (0..self.cfg.servers).filter(|&s| self.root.mine[ix(s)].shut).collect::<Vec<_>>() {
                down(&mut self.root, s);
            }
            for (_, f) in self.root.plan.clone().into_iter().filter(|p| p.0 == now) {
                match f {
                    Fault::Hang(s, ticks) if self.servers[ix(s)].up => self.root.mine[ix(s)].hangs = now + ticks,
                    Fault::Hang(..) => {}
                    Fault::Crash => {
                        self.root.dark = true;
                        (0..self.cfg.servers).for_each(|s| down(&mut self.root, s));
                    }
                    Fault::Delete(what) => self.root_deleted(what, now),
                }
            }
        }
        let next = self.root.falls.pop();
        if next.is_none() && core::mem::take(&mut self.root.dark) {
            self.root_dark();
        }
        next
    }

    /// The computer crashed, every server down: each line no flush covered
    /// goes, and each `start` not flushed; what is left reads whole.
    fn root_dark(&mut self) {
        let r = &mut self.root;
        for s in &mut r.starts {
            *r.reach.entry("lines lost").or_default() += s.written - s.flushed;
            s.written = s.flushed;
        }
        for h in r.folders.values_mut().flat_map(|f| f.holds.values_mut()) {
            h.stands = h.stands.take().filter(|s| s.flushed);
        }
        self.root_reads("after a crash of the computer");
    }

    /// Clauses (2) and (4) for a reader with no server (DISK 2.11), on every
    /// table.
    pub(crate) fn root_reads(&self, when: &str) {
        for of in self.root.folders.keys() {
            let (mark, _, rows, _) = self.root.read(of, u64::MAX, &self.journals);
            if let Some(id) = mark.id() {
                self.root_whole(of, id, &rows, when);
            }
        }
    }

    /// `data/` goes whole, or one table's folder: the monitors begin those
    /// tables again.
    fn root_deleted(&mut self, what: Option<&str>, now: u32) {
        let gone: BTreeSet<String> = self.root.folders.keys().map(|(name, _)| name.clone()).collect();
        self.root.folders.retain(|(name, _), _| what.is_some_and(|w| w != *name));
        if what.is_none() {
            self.root.data += 1;
            self.root.noted.clear();
            for s in &mut self.root.starts {
                s.touched = None;
            }
        }
        for name in gone.into_iter().filter(|name| what.is_none_or(|w| w == *name)) {
            let id = self.id(&name);
            if what.is_none() {
                self.objects.forget(&name);
            }
            self.root.deleted.insert(name, now);
            self.applied.retain(|((r, _), _), _| *r != id);
            self.monitor.forget(id);
            self.configs.forget(id);
            // What a follower was given of it, it still applies.
            for (d, m) in self.store.iter_mut().zip(&self.root.mine) {
                d.written.retain(|&(r, g), _| r != id || m.follows.contains_key(&Group { resource: r, group: g }));
            }
        }
    }

    /// A server's life ends: its record and its tables, as a kill, a clean
    /// stop or a crash of the computer leaves them.
    pub(crate) fn root_ends(&mut self, server: u32) {
        if !self.root.on {
            return;
        }
        let idle = self.root.idle(server, self.now);
        let r = &mut self.root;
        let stops = r.rng.below(3) == 0;
        let end = match (r.dark, stops && !idle) {
            (true, _) => End::Dark,
            (_, true) => End::Stopped,
            _ => End::Killed,
        };
        let s = &mut r.starts[ix(r.live[ix(server)])];
        s.up = false;
        let m = core::mem::take(&mut r.mine[ix(server)]);
        if end == End::Stopped {
            let last = self.store[ix(server)].last();
            (s.written, s.flushed, s.touched) = (last, last, None);
            for (of, t) in &m.tables {
                let Table::Held(hold) = t else { continue };
                let h = r.folders.get_mut(of).and_then(|f| f.holds.get_mut(&hold.0));
                if let Some(h) = h.filter(|h| h.ino == hold.1) {
                    h.upto = Some(last);
                }
            }
        }
    }

    /// The root at a server's tick, before the rest: false while it hangs
    /// or its process stopped. A server that wakes takes what came to it.
    /// Each take whose time has come makes a step. Twice a lease it looks at
    /// each table it holds: `io` looks more often, at each touch (DISK 2.5),
    /// so a beaten holder has longer here to do harm.
    pub(crate) fn root_tick(&mut self, server: u32, out: &mut Out<'_, Msg>) -> bool {
        if !self.root.on {
            return true;
        }
        if self.root.idle(server, out.now) {
            return false;
        }
        if core::mem::take(&mut self.root.mine[ix(server)].hangs) > 0 {
            self.monitor.wakes_late(server, out.now);
            let d = &self.store[ix(server)];
            self.root.mine[ix(server)].late = d.last() > d.durable();
            for (from, to, msg) in core::mem::take(&mut self.root.mine[ix(server)].kept) {
                crate::exec::World::deliver(self, from, to, msg, out);
            }
        }
        for name in self.root.mine[ix(server)].takes.keys().cloned().collect::<Vec<_>>() {
            self.root_step(server, &name, out.now);
        }
        self.root_serve(server, out.now);
        self.root_reads_on(server, out);
        self.root_evens(server, out.now);
        self.root_beside(server, out.now);
        self.root_saves(server, out);
        if out.now.is_multiple_of(LEASE / 2) {
            rule!("dir-lease.8/rest", {
                let m = &mut self.root.mine[ix(server)];
                let all = m.ids.keys().flat_map(|&resource| (0..2).map(move |group| Group { resource, group }));
                m.due[1].extend(all);
                self.root_look(server);
            });
        }
        !self.root.idle(server, out.now)
    }

    /// The end of a server's tick: its record touched, or found gone.
    pub(crate) fn root_touch(&mut self, server: u32, now: u32) {
        if !self.root.on {
            return;
        }
        let r = &mut self.root;
        let s = &mut r.starts[ix(r.live[ix(server)])];
        if s.data == r.data {
            s.touched = Some(now);
        } else {
            self.root_gone(server);
        }
    }

    /// `data/` went from under `server`: its process stops.
    fn root_gone(&mut self, server: u32) {
        let m = &mut self.root.mine[ix(server)];
        if !core::mem::replace(&mut m.shut, true) {
            self.root.hit("gone", 1);
        }
    }

    /// A message to a server that hangs, kept until it wakes.
    pub(crate) fn root_keeps(&mut self, from: u32, to: u32, msg: Msg) {
        self.root.mine[ix(to)].kept.push((from, to, msg));
    }

    /// One step of `server`'s take of `name`, if its time has come.
    fn root_step(&mut self, server: u32, name: &str, now: u32) {
        let k = ix(server);
        let r = &mut self.root;
        let Some(mut t) = r.mine[k].takes.get(name).filter(|t| t.due <= now).cloned() else { return };
        let due = r.next(now);
        // The folders it opened are those it goes on in (2.3 step 1): one
        // deleted since, the take is beaten, whatever is at its path now.
        let open = |m: &Made| r.folders.get(&of(name, m.group)).is_some_and(|f| f.ino == m.folder);
        let next = match t.step {
            Step::Judge => return self.root_judge(server, name, (now, due)),
            _ if !t.made.iter().all(open) => None,
            Step::Make(at) => {
                r.ino += 1;
                let (ino, start) = (r.ino, r.live[k]);
                let m = &mut t.made[ix(at)];
                match r.folders.get_mut(&of(name, m.group)).map(|f| f.holds.entry(m.hold.0)) {
                    Some(Entry::Vacant(e)) => {
                        e.insert(Hold { ino, start, upto: None, stands: None });
                        m.hold.1 = ino;
                        Some(if at + 1 < len32(&t.made) { Step::Make(at + 1) } else { Step::List })
                    }
                    _ => None,
                }
            }
            Step::List => {
                // `dir-lease.13`: a make can land below the true holder. Off,
                // the take holds whatever came above it.
                let above = t.made.iter().any(|m| r.top(&of(name, m.group)) > m.hold.0);
                if rule!("dir-lease.13", above, off = false) {
                    r.hit("gave way", 1);
                    None
                } else {
                    // `dir-lease.16`: after every row queued. Off, after the
                    // last one flushed.
                    let queued = self.journals[k].next();
                    t.own = (rule!("dir-lease.16/place", queued, off = self.store[k].durable() + 1), queued);
                    Some(Step::Read)
                }
            }
            Step::Read => {
                t.made.iter().for_each(|m| self.root_read(server, name, m, t.own));
                Some(Step::Look)
            }
            Step::Look if t.made.iter().all(|m| r.looks(&of(name, m.group), m.hold)) => {
                for m in core::mem::take(&mut t.made) {
                    self.root.hit(m.from, 1);
                    self.root_holds(server, of(name, m.group), m.hold);
                }
                Some(Step::Judge)
            }
            Step::Look => None,
        };
        let r = &mut self.root;
        if next.is_none() {
            r.hit("beaten", 1);
            // It wrote no line under a hold it made, which another take would
            // wait for.
            for m in core::mem::take(&mut t.made) {
                let h = r.folders.get_mut(&of(name, m.group)).and_then(|f| f.holds.get_mut(&m.hold.0));
                if let Some(h) = h.filter(|h| h.ino == m.hold.1) {
                    h.upto = Some(t.own.0.saturating_sub(1));
                }
            }
        }
        (t.step, t.due) = (next.unwrap_or(Step::Judge), due);
        r.mine[k].takes.insert(String::from(name), t);
    }

    /// A take's first step: who holds each group of `name` that waits is
    /// known, and the free ones that are `server`'s to take come next, at tick
    /// `due`; with none that waits it is over. A table not founded yet, and
    /// under `one` any, is taken whole: who has group 0 takes group 1, whoever
    /// made a hold there (2.10).
    fn root_judge(&mut self, server: u32, name: &str, (now, mut due): (u32, u32)) {
        let k = ix(server);
        let r = &mut self.root;
        let waits = |g: &u16| matches!(r.mine[k].tables.get(&of(name, *g)), Some(Table::Taking(_)));
        let waits: Vec<u16> = (0..2).filter(waits).collect();
        if waits.is_empty() {
            r.mine[k].takes.remove(name);
            return;
        }
        // `dir-lease.2`: every hold made before anything is read. Off, the
        // groups are read first.
        if !rule!("dir-lease.2", true, off = false) {
            for &g in &waits {
                let early = r.read(&of(name, g), u64::MAX, &self.journals);
                r.mine[k].early.entry(of(name, g)).or_insert(early);
            }
        }
        // A folder deleted under a root that held the table: refused.
        let stands = |g| r.folders.get(&of(name, g)).is_some_and(|f| f.holds.values().any(|h| h.stands.is_some()));
        let stands = (0..2).all(stands);
        if !stands && rule!("disk-incarnation.2/note", r.noted.contains(name), off = false) {
            r.hit("refused", 1);
            r.mine[k].takes.remove(name);
            r.mine[k].tables.extend(waits.into_iter().map(|g| (of(name, g), Table::Broken)));
            return;
        }
        let whole = !r.apart || !matches!(r.mark(name), Mark::Kept(_));
        let mut made = Vec::new();
        for group in waits {
            let (its, first) = (of(name, group), made.is_empty());
            let holder = r.holder(&of(name, if whole && first { 0 } else { group }), server, now);
            let from = match holder {
                Ok(_) if whole && !first => Some("taken whole"),
                Ok(_) => None,
                Err(from) if whole => (group == 0 || !first).then_some(from),
                Err(from) => r.turn(server, &its, now).then_some(from),
            };
            if holder.is_ok() {
                r.mine[k].evens.met(&its);
            }
            r.mine[k].tables.insert(its.clone(), Table::Taking(holder.ok().filter(|_| from.is_none())));
            if let Some(from) = from {
                if r.gave(server, &its) {
                    r.hit("came back", 1);
                }
                r.ino += 1;
                let n = r.top(&its) + 1;
                let folder = r.folders.entry(its).or_insert(Folder { ino: r.ino, ..Folder::default() }).ino;
                made.push(Made { group, folder, hold: (n, 0), from });
            }
        }
        let step = if made.is_empty() { Step::Judge } else { Step::Make(0) };
        due = match step {
            Step::Judge => now + 1,
            _ if r.rng.below(8) == 0 => now + 20 + r.rng.below(80),
            _ => due,
        };
        r.mine[k].takes.insert(String::from(name), Take { step, due, made, own: (0, 0) });
    }

    /// Steps 2 to 4 of a take (DISK 2.3) for one group: the lines read and
    /// flushed, and `start` written; the monitor's look at them.
    fn root_read(&mut self, server: u32, name: &str, m: &Made, own: (u64, u64)) {
        let its = of(name, m.group);
        let r = &mut self.root;
        let early = r.mine[ix(server)].early.remove(&its);
        let (mark, ranges, rows, saved) = early.unwrap_or_else(|| r.read(&its, m.hold.0, &self.journals));
        for range in &ranges {
            let s = &mut r.starts[ix(range.start)];
            s.flushed = s.written;
        }
        let first = |c: &u64| {
            let (j, chain) = row_in(&self.journals, server, *c);
            j.batch(chain).is_some_and(|b| !b.is_empty())
        };
        let mark = match mark {
            // A take that reads its candidate's first entry keeps the id.
            Mark::Candidate(id) if m.group == 0 && rows.iter().any(first) => Mark::Kept(id),
            mark => mark,
        };
        // One beaten already reads what it may: its look stops it.
        if let Some(id) = mark.id().filter(|_| self.root.looks(&its, m.hold)) {
            self.root_whole(&its, id, &rows, &format!("read by server {server} for hold {}", m.hold.0));
        }
        // Clause (4): no line queued by now is this hold's own.
        if let Some(resource) = mark.id() {
            let of = Some(Group { resource, group: m.group });
            let old = (own.0..own.1).find(|&chain| self.journals[ix(server)].group_of(chain) == of);
            assert!(
                old.is_none(),
                "monitor: root: {name}, group {}, held by server {server}: its own lines begin at {}, and line {old:?} \
                 was queued under an older hold",
                m.group,
                own.0
            );
        }
        let named = self.root_log(server, &rows);
        let r = &mut self.root;
        let Some(f) = r.folders.get_mut(&its) else { return };
        let Some(h) = f.holds.get_mut(&m.hold.0).filter(|h| h.ino == m.hold.1) else { return };
        if let Mark::Kept(_) = mark {
            r.noted.insert(String::from(name));
        }
        // `dir-lease.16`: `start` flushed before the holder adds anything.
        let flushed = rule!("dir-lease.16", true, off = false);
        h.stands = Some(Stands { ranges, own: own.0, mark, saved, flushed });
        // The monitor: a line written by now was read or counts for nothing,
        // and this hold's lines begin.
        for s in f.spans.iter_mut().filter(|s| s.0 .0 < m.hold.0) {
            s.3 = s.3.min(r.starts[ix(s.1)].written);
        }
        f.spans.push((m.hold, r.live[ix(server)], own.1, u64::MAX));
        if m.hold.0 > f.newest {
            (f.named, f.newest) = (named.entries.iter().map(|(i, e)| (*i, e.0)).collect(), m.hold.0);
        }
    }

    /// A group's log as `rows` hold it, read in order.
    pub(crate) fn root_log(&self, server: u32, rows: &[u64]) -> GroupLog {
        let mut log = GroupLog::default();
        for &c in rows {
            let (j, chain) = row_in(&self.journals, server, c);
            let row = j.node_row(chain).expect("full: a row read is in its journal");
            log.take(&kernel::Row { chain: c, ..row });
        }
        log
    }

    /// Clauses (2) and (4) of `root`: the rows a reader counts of a group
    /// were each written under the hold it counts them for, before the next
    /// one's take read; and every entry any copy applied is among them.
    fn root_whole(&self, of: &Of, id: [u8; 16], rows: &[u64], when: &str) {
        let (Some(f), (name, group)) = (self.root.folders.get(of), of) else { return };
        for &c in rows {
            let (server, chain) = ((c >> 48) - 1, c & ((1 << 48) - 1));
            let of = |s: u32| Some(&self.root.starts[ix(s)]).filter(|s| u64::from(s.server) == server);
            let counts = f.spans.iter().any(|s| of(s.1).is_some_and(|t| (s.2..=s.3.min(t.written)).contains(&chain)));
            assert!(
                counts,
                "monitor: root: {name}, {when}: a row counted, server {server}'s line {chain}, was written under a hold \
                 after the next one's take had read"
            );
        }
        let log = self.root_log(0, rows);
        for (&(_, index), &term) in self.applied.iter().filter(|a| a.0 .0 == (id, *group)) {
            let got = log.entries.get(&index).map(|e| e.0);
            assert!(
                got == Some(term),
                "monitor: root: {name}, {when}: entry {index} of group {group}, applied in term {term}, reads {got:?}"
            );
        }
    }

    /// Clause (1) of `root`: `server` applied entry `index` of a group, so
    /// it may answer from it; the newest written `start` names it, unless
    /// that `start` is its own hold's.
    pub(crate) fn root_applied(&self, server: u32, key: ([u8; 16], u16), index: u64, term: u64) {
        let Some(m) = self.root.mine.get(ix(server)) else { return };
        let Some(of) = m.of(key) else { return };
        let (Some(Table::Held(hold) | Table::Lost(hold)), Some(f)) = (m.tables.get(&of), self.root.folders.get(&of))
        else {
            return;
        };
        let named = f.newest <= hold.0 || f.named.get(&index) == Some(&term);
        assert!(
            named,
            "monitor: root: server {server}, beaten at hold {} of {}, applied entry {index} of group {}, which the \
             start of hold {} does not name",
            hold.0, of.0, of.1, f.newest
        );
    }

    /// A group taken: the old holds deleted, lowest first, and its log as
    /// read, for the world's readers of it.
    fn root_holds(&mut self, server: u32, of: Of, hold: Name) {
        let f = self.root.folders.get_mut(&of).expect("full: a look that passed has its folder");
        f.holds.retain(|n, _| *n >= hold.0);
        let id = f.holds[&hold.0].stands.as_ref().and_then(|s| s.mark.id());
        let (_, _, rows, _) = self.root.read(&of, hold.0, &self.journals);
        let log = self.root_log(server, &rows);
        let m = &mut self.root.mine[ix(server)];
        m.evens.taken(&of);
        if let Some(id) = id {
            m.ids.insert(id, of.0.clone());
            self.store[ix(server)].written.insert((id, of.1), log);
        }
        m.tables.insert(of, Table::Held(hold));
    }

    /// A step's store asks, as `io`'s store thread takes them: one for a
    /// group that was open there, lost or given, waits for every row its
    /// thread handed out to be flushed, and asks that flush (2.4). No table
    /// here closes alone or is dropped, so a look finds none marked gone.
    pub(crate) fn root_asks(&mut self, server: u32, thread: u32, asks: &mut Vec<StoreAsk>, out: &mut Out<'_, Msg>) {
        let last = self.servers[ix(server)].lives.last().and_then(|l| l[ix(thread)].chains.last().copied());
        for ask in asks.drain(..) {
            if ask.form == LOOK {
                let t = &mut self.servers[ix(server)].threads[ix(thread)];
                t.queue.push_back(In::Store { resource: ask.resource, form: LOOK, id: [0; 16] });
                continue;
            }
            assert!(ask.form <= GIVE, "sim: no table of the shared root closes alone, or is dropped");
            let node = &self.servers[ix(server)].threads[ix(thread)].node;
            let open = ask.form == GIVE || node.id(ask.resource).is_some() && ask.form == WRITE;
            // An open's asks are of group 0.
            let holds = [0, 1].map(|g| node.resource(&ask.name, g).is_some());
            let group = u16::from(holds == [false, true]);
            let upto = last.filter(|_| open).unwrap_or(0);
            self.root.mine[ix(server)].asks.push(Asking { thread, group, upto, ask, told: None });
            if upto > self.store[ix(server)].durable() {
                self.start_flush(server, out);
            }
        }
        self.root_serve(server, self.now);
    }

    /// The store thread's loop (`io`'s `store.rs`): each ask's group taken,
    /// and each ask answered once it is; meanwhile its thread told the
    /// holder, once each time it changes.
    pub(crate) fn root_serve(&mut self, server: u32, now: u32) {
        let durable = self.store[ix(server)].durable();
        let mut k = 0;
        while k < self.root.mine[ix(server)].asks.len() {
            let a = &self.root.mine[ix(server)].asks[k];
            if rule!("dir-lease.16/place", a.upto > durable, off = false) {
                k += 1;
                continue;
            }
            let (its, upto) = ((a.ask.name.clone(), a.group), a.upto);
            let (form, thread, resource) = (a.ask.form, a.thread, a.ask.resource);
            if form == GIVE {
                self.root.gives(server, &its, upto);
                self.root.mine[ix(server)].asks[k].ask.form = WRITE;
                self.root.retake(server, &its, now);
            }
            let id = self.root.follows(&its, server, now).filter(|_| self.root.apart);
            let r = &mut self.root;
            let m = &mut r.mine[ix(server)];
            match (m.tables.get(&its), id) {
                (None, _) => m.want(&its.0, now),
                (Some(Table::Taking(_)), Some(id)) => {
                    m.asks.remove(k);
                    m.ids.insert(id, its.0);
                    let t = &mut self.servers[ix(server)].threads[ix(thread)];
                    t.queue.push_back(In::Store { resource, form: KEEP, id });
                }
                (Some(&Table::Taking(holder)), None) => {
                    let told = core::mem::replace(&mut m.asks[k].told, holder);
                    if let Some(address) = holder.filter(|h| told != Some(h) && !r.dials.untold) {
                        self.root_tells(server, thread, resource, address);
                    }
                    k += 1;
                }
                (Some(Table::Broken), _) => {
                    m.asks.remove(k);
                    self.root_tells(server, thread, resource, "");
                }
                (Some(Table::Lost(_)), _) if form == KEEP => _ = m.asks.remove(k),
                (Some(Table::Lost(_)), _) => {
                    r.hit("retaken", 1);
                    r.retake(server, &its, now);
                }
                (Some(&Table::Held(hold)), _) => {
                    let ask = m.asks.remove(k).ask;
                    if let Some((form, id)) = self.root_answers(server, &ask, &its, hold) {
                        self.root.mine[ix(server)].ids.insert(id, its.0);
                        let t = &mut self.servers[ix(server)].threads[ix(thread)];
                        t.queue.push_back(In::Store { resource, form, id });
                    } else {
                        // The look before a create failed: taken again.
                        self.root.loses(server, &its);
                        let m = &mut self.root.mine[ix(server)];
                        m.asks.insert(k, Asking { thread, group: its.1, upto: 0, ask, told: None });
                    }
                }
            }
        }
    }

    /// One ask on a group held (`io`'s `Store::ask`): the answer's form and
    /// id; none when a create's look finds the group lost.
    fn root_answers(&mut self, server: u32, a: &StoreAsk, its: &Of, hold: Name) -> Option<(u8, [u8; 16])> {
        let key = self.root.folders.get(its).and_then(|f| f.holds.get(&hold.0)).filter(|h| h.ino == hold.1);
        let mark = key.and_then(|h| h.stands.as_ref()).map_or(Mark::None, |s| s.mark);
        let (form, id) = match (a.form, mark) {
            (WRITE | CREATE, Mark::Kept(id)) => (KEEP, id),
            (WRITE, Mark::Candidate(c)) => (WRITE, c),
            (WRITE, Mark::None) => {
                self.root.marks(server, &a.name, Mark::Candidate(a.id));
                (WRITE, a.id)
            }
            (CREATE, _) if !self.root.looks(its, hold) => return None,
            (CREATE, _) => {
                self.objects.founds(&a.name, a.id);
                if self.root.deleted.contains_key(&a.name) {
                    self.root.hit("refounded", 1);
                }
                (CREATE, a.id)
            }
            (KEEP, _) => {
                self.root.marks(server, &a.name, Mark::Kept(a.id));
                (KEEP, a.id)
            }
            (form, _) => panic!("monitor: one-id: a store ask of form {form}"),
        };
        if form != WRITE {
            self.root.noted.insert(a.name.clone());
        }
        Some((form, id))
    }

    /// Form 15 (SHAPES 10.4) into a thread's queue: the live server at
    /// `address` holds the table numbered `resource`, `""` for none.
    fn root_tells(&mut self, server: u32, thread: u32, resource: u64, address: &str) {
        let mut body = Vec::new();
        put_hand(&mut body, &Hand::Holder { resource, address });
        self.servers[ix(server)].threads[ix(thread)].queue.push_back(In::Hand(body));
    }

    /// A step's rows handed to the journal, and the fresh reads it asked a
    /// look for: made at once when no flush is under way, else as it lands.
    pub(crate) fn root_wrote(&mut self, server: u32, thread: u32, rows: &[kernel::Row], flush: bool, looks: &[Group]) {
        let busy = self.store[ix(server)].flushing();
        if !busy {
            self.root_filed(server);
        }
        let m = &mut self.root.mine[ix(server)];
        if flush {
            m.due[0].extend(rows.iter().map(|r| r.group));
        }
        if !looks.is_empty() {
            m.due[1].extend(looks);
            m.readers.push(thread);
            if !busy && self.root_look(server) {
                self.root_looked(server);
            }
        }
    }

    /// The rows handed out are in the file: the journal writes them as they
    /// come, flushed or not, but for those that come during a flush.
    pub(crate) fn root_filed(&mut self, server: u32) {
        let r = &mut self.root;
        r.starts[ix(r.live[ix(server)])].written = self.store[ix(server)].last();
    }

    /// A flush starts: its rows' groups are looked at as it lands.
    pub(crate) fn root_writes(&mut self, server: u32) {
        let r = &mut self.root;
        if r.on {
            let m = &mut r.mine[ix(server)];
            let due = core::mem::take(&mut m.due[0]);
            m.due[1].extend(due);
        }
    }

    /// A flush landed: the look, before its marks; false when the process
    /// stops at it.
    pub(crate) fn root_lands(&mut self, server: u32, covers: u64) -> bool {
        if !self.root.on {
            return true;
        }
        let r = &mut self.root;
        let s = &mut r.starts[ix(r.live[ix(server)])];
        s.flushed = s.flushed.max(covers);
        self.root_look(server)
    }

    /// The fresh reads that waited for a look: each thread's last mark
    /// again.
    pub(crate) fn root_looked(&mut self, server: u32) {
        for thread in core::mem::take(&mut self.root.mine[ix(server)].readers) {
            let t = &mut self.servers[ix(server)].threads[ix(thread)];
            t.queue.push_back(In::Durable { own: t.posted });
        }
    }

    /// The look (DISK 2.5), for the groups due: the log's name, then each
    /// group's hold. One that fails loses its group, told to each thread
    /// that has it, before any mark. False when `data/` went.
    fn root_look(&mut self, server: u32) -> bool {
        let m = &mut self.root.mine[ix(server)];
        let (due, late) = (core::mem::take(&mut m.due[1]), core::mem::take(&mut m.late));
        // `dir-lease.8`. Off, no look is made.
        if due.is_empty() || !rule!("dir-lease.8", true, off = false) {
            return true;
        }
        if self.root.gone(server) {
            self.root_gone(server);
            return false;
        }
        for g in due {
            let m = &self.root.mine[ix(server)];
            let Some(its) = m.of((g.resource, g.group)) else { continue };
            let Some(&Table::Held(hold)) = m.tables.get(&its) else { continue };
            if self.root.looks(&its, hold) {
                continue;
            }
            self.root.hit("lost", 1);
            self.root.hit("lost by one that woke", u64::from(late));
            self.root.loses(server, &its);
            let address = self.root.holder(&its, server, self.now).unwrap_or("");
            self.root_away(server, &its, address);
        }
        true
    }

    /// Each thread of `server` that has group `its` told that it is not held
    /// here.
    pub(crate) fn root_away(&mut self, server: u32, its: &Of, address: &str) {
        for thread in 0..len32(&self.servers[ix(server)].threads) {
            let node = &self.servers[ix(server)].threads[ix(thread)].node;
            if let Some(n) = self.root.with_it(its.1).into_iter().find_map(|g| node.resource(&its.0, g)) {
                self.root_tells(server, thread, n, address);
            }
        }
    }

    /// The restores whose thread's rows are flushed: each asks for its
    /// table's take and waits while it runs, holding up no other, as `io`'s
    /// reader does (SHELL 2.6, 2.15). The rows of its groups, each group's in
    /// turn, that its `start` names, then this start's own, numbered from 1;
    /// one empty last piece for a group lost.
    pub(crate) fn root_restores(&mut self, server: u32, out: &mut Out<'_, Msg>) {
        let ready = self.store[ix(server)].ready();
        let m = &mut self.root.mine[ix(server)];
        for (_, _, r) in &ready {
            if let Some(name) = m.ids.get(&r.resource).cloned() {
                m.want(&name, self.now);
            }
        }
        m.reads.extend(ready);
        let reads = core::mem::take(&mut m.reads);
        let mut told = BTreeSet::new();
        for (thread, upto, r) in reads {
            let groups = r.group.map_or(vec![0, 1], |g| vec![g]);
            let m = &self.root.mine[ix(server)];
            let its = r.group.and_then(|g| m.of((r.resource, g)));
            let its = its.filter(|its| matches!(m.tables.get(its), Some(Table::Taking(_))));
            if its.and_then(|its| self.root.follows(&its, server, self.now)) == Some(r.resource) {
                self.root_follows(server, thread, r, out);
                continue;
            }
            let rows = groups.iter().map(|&g| Some((g, self.root_rows(server, (r.resource, g), upto)?)));
            let Some(rows) = rows.collect::<Option<Vec<_>>>() else {
                self.root.mine[ix(server)].reads.push((thread, upto, r));
                continue;
            };
            let m = &self.root.mine[ix(server)];
            let its = m.of((r.resource, groups[0])).unwrap_or_default();
            // One lost while no copy of it was open was told to nobody: no
            // copy starts (`io`'s `kthread.rs`).
            if let Some(Table::Lost(_)) = m.tables.get(&its) {
                if let Some(n) = self.servers[ix(server)].threads[ix(thread)].node.held(&r.resource) {
                    self.root_tells(server, thread, n, "");
                }
            } else if let Some(address) = m.tables.get(&its).and_then(Table::away).filter(|_| told.insert(its.clone()))
            {
                self.root_away(server, &its, address);
            }
            let mut loads = Vec::new();
            // A copy that holds nothing loads its saved rows, and reads the
            // lines past them alone (spec/DISK.md 2.7).
            let of: Vec<Vec<u64>> = rows
                .into_iter()
                .map(|(g, rows)| match self.root_loads(server, (r.resource, g), upto).filter(|_| r.anew) {
                    Some((mut its, rows)) => {
                        loads.append(&mut its);
                        rows
                    }
                    None => rows,
                })
                .collect();
            let rows = (1..).zip(of.into_iter().flatten()).map(|(n, c)| {
                let (j, chain) = row_in(&self.journals, server, c);
                kernel::Row { chain: n, ..j.node_row(chain).expect("full: a row read is in its journal") }
            });
            let rows: Vec<kernel::Row> = rows.collect();
            let last = len64(&rows);
            self.servers[ix(server)].threads[ix(thread)].queue.extend(loads);
            self.restored(server, thread, (&r, upto), spread(rows, PIECE, 1, last), out);
        }
    }

    /// A read-back's answer ([`crate::full_disk::Disk::back`]); on a shared
    /// root its rows are numbered as a restore's are.
    pub(crate) fn back(&self, server: u32, b: &Back) -> Option<Vec<kernel::Row>> {
        let row = |c| {
            let (j, chain) = row_in(&self.journals, server, c);
            j.node_row(chain)
        };
        let mut got = self.store[ix(server)].back(b, row)?;
        if self.root.on {
            let rows = self.root_rows(server, (b.group.resource, b.group.group), u64::MAX)?;
            for e in &mut got {
                let c = if e.chain >> 48 == 0 { at(server, e.chain) } else { e.chain };
                e.chain = (1..).zip(&rows).find(|r| *r.1 == c)?.0;
            }
        }
        Some(got)
    }

    /// A group's rows as this start's reader finds them, its own to `upto`;
    /// none while its take runs.
    pub(crate) fn root_rows(&self, server: u32, key: ([u8; 16], u16), upto: u64) -> Option<Vec<u64>> {
        let m = &self.root.mine[ix(server)];
        if let Some(f) = m.follows.get(&Group { resource: key.0, group: key.1 }) {
            return Some(f.lines.clone());
        }
        let mut rows = Vec::new();
        match m.tables.get(&m.of(key)?)? {
            t @ Table::Taking(_) if t.away().is_none() => return None,
            Table::Taking(_) | Table::Lost(_) | Table::Broken => {}
            Table::Held(_) => {
                if let Some((_, s)) = self.root.standing(server, key) {
                    let own = Range { start: self.root.live[ix(server)], lo: s.own, hi: upto };
                    for r in s.ranges.iter().chain([&own]) {
                        let _ = self.root.lines(r, key, &self.journals, &mut rows);
                    }
                }
            }
        }
        Some(rows)
    }

    /// Clauses (5) and (8) of `root`: what is still to come on the root, if
    /// anything. With `but`, a table whose folder alone was deleted is let
    /// off.
    pub(crate) fn root_unsettled(&self, led: &BTreeSet<([u8; 16], u16)>, but: bool) -> Option<String> {
        let off = |name: &String| but && self.root.cut(name);
        for (k, m) in (0u32..).zip(&self.root.mine) {
            if self.root.idle(k, self.now) {
                return Some(format!("server {k} hangs or stops"));
            }
            for (of, t) in m.tables.iter().filter(|(of, _)| !off(&of.0)) {
                let (name, g) = of;
                match t {
                    Table::Held(hold) if self.root.looks(of, *hold) => {
                        if !led.contains(&(self.id(name), *g)) {
                            return Some(format!("group {g} of {name}, held by server {k}, has no copy that leads"));
                        }
                    }
                    Table::Taking(_) if self.root_abreast(k, of) => {}
                    Table::Taking(Some(a))
                        if m.asks.iter().any(|w| w.ask.name == *name && w.group == *g && w.told == Some(a)) => {}
                    // Who waits for a table taken whole asks for group 0.
                    Table::Taking(Some(_)) if !self.root.apart && *g == 1 => {}
                    t => return Some(format!("server {k}'s group {g} of {name} is {t:?}")),
                }
            }
            let waits =
                |a: &&Asking| !matches!(m.tables.get(&(a.ask.name.clone(), a.group)), Some(Table::Taking(Some(_))));
            if let Some(a) = m.asks.iter().filter(|a| !off(&a.ask.name)).find(waits) {
                return Some(format!("server {k} waits for {a:?}"));
            }
        }
        self.root.unshared(self.now)
    }

    /// What was deleted of table `name`, if anything: its folder, or `data/`
    /// whole.
    #[must_use]
    pub fn deleted(&self, name: &str) -> Option<&'static str> {
        let what = if self.root.data > 0 { "a deleted data/" } else { "a deleted folder" };
        self.root.deleted.contains_key(name).then_some(what)
    }

    /// Whether its servers share one root.
    #[must_use]
    pub const fn shares(&self) -> bool {
        self.root.on
    }

    /// Whether an open of the resource at place `resource` of the
    /// configuration's list, or of `extra` past its end, is answered on
    /// `server`: it holds each group, or follows those it does not, as it
    /// cannot where the groups are not apart; and some machine can say what
    /// it holds ([`FullWorld::can_open`]).
    #[must_use]
    pub fn answered(&self, server: u32, resource: u32) -> bool {
        let id = self.id(self.cfg.resources.get(ix(resource)).copied().unwrap_or(EXTRA));
        (self.root.apart || (0..2).all(|g| self.root.held(server, (id, g)))) && self.can_open(id)
    }

    /// What this seed reached of the root's cases.
    #[must_use]
    pub const fn reach(&self) -> &Reach {
        &self.root.reach
    }

    /// The root's dials, from the next seed's reset to the one after they
    /// are set again.
    pub const fn set_root_dials(&mut self, dials: Dials) {
        self.root.dials = dials;
    }

    /// The root in words, for a seed that does not settle.
    #[must_use]
    pub fn root_words(&self) -> String {
        let mut t = String::new();
        for (k, m) in self.root.mine.iter().enumerate() {
            t.push_str(&format!("root: server {k} {:?} takes {:?} asks {:?}\n", m.tables, m.takes, m.asks));
        }
        for (of, f) in &self.root.folders {
            t.push_str(&format!("root: {of:?} {:?}\n", f.holds));
        }
        t
    }
}
