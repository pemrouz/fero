//! The world's disk (spec/SHELL.md 5.1): what one server's journal holds,
//! as Node's rows reach it, flushes and all.
//!
//! **Writes and flushes.** Each step's rows go into the journal at once
//! ([`crate::full_journal::Journal::put_node_row`]), as the page cache
//! takes them. A step that says "flush" starts a flush when none is under
//! way, or asks for one more; a flush covers every row written before it
//! starts and lands some ticks later ([`flush_ticks`]); at the server's
//! first tick at or past its landing, before its `Tick`, Node is given the
//! durable mark (tape kind 4), and a flush asked meanwhile starts then.
//!
//! **A crash** loses the flush under way and every row past the last flush
//! that landed: the next life's first chain number is one past that mark,
//! and the lost rows' bytes stay where they were, ended by the next
//! segment's first chain number.
//!
//! **The log views** ([`GroupLog`]): for each group, each index's term and
//! row, and the hard state, both as written and as the landed flushes cover
//! them. The monitors, the log feed and the seed's end read them.
//!
//! **Answers.** A restore is answered as `io`'s reader answers one, in kind
//! 6's pieces ([`pieces`]), once the durable mark covers its last; a
//! read-back at once, from the rows written ([`Disk::back`]).
//!
//! **Free space** ([`Disks`]; `short`, spec/HEAL.md 5.1 and 2.11). Each
//! machine's disk has 0 to 2 spans, drawn at each reset from a stream of
//! their own ([`Disks::plan`]), so no other configuration draws or hashes
//! otherwise: each from a tick in 20 to 379 and lasting 20 to 219 ticks,
//! its free space at first 0 or, half the time, the reserve plus 0 to
//! 4 MiB, less the rows its server writes in it, as on a real disk;
//! outside every span it is 1 TiB. The world posts as `io`'s journal does
//! (`FullWorld::post_free`): at each server tick, to each kernel thread of
//! the life that has had no post, whose share may have drifted
//! ([`kernel::full::drifted`]), or whose count of threads or disk's
//! snapshot room (its threads' largest) changed. A
//! thread's rows written are counted as its steps hand them, since the
//! world writes a step's rows at once. Only `short` posts, so every other
//! configuration's Nodes stay at room.
//!
//! **`disk-full`** (`journal.15`): (1) an `ANSWER` `disk-full` on a client
//! link answers a write with a change that is not a remove (`data`), read
//! by the `frames` monitor beside the ask's other checks
//! (`full_monitor.rs`); (2) it goes only from a server whose disk was in a
//! span within the last [`AFTER`] ms of world time, so (3) once a disk has
//! been out of its spans that long its server refuses no write `disk-full`
//! (`FullWorld::disk_full`). A server that judged the write sends the
//! refusal: on the client link, or on a member link for an ask forwarded
//! to it. Every configuration reads (2), and those with no span may refuse
//! none.

use crate::exec::Out;
use crate::full::{FullConfig, FullWorld, In, Msg, T_FLUSH, T_LANDED, T_RESTORE};
use crate::full_journal::Journal;
use crate::full_machines::Changes;
use crate::full_threads::Setting;
use crate::num::{ix, ix64, len32, len64};
use crate::rng::{mix, Rng};
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::vec::Vec;
use kernel::{Back, NodeIn, Restore, Row, RowBody};
use wire::ask::{Ask, AskKind, Item, Write};
use wire::change::Type;
use wire::tape::{Ends, Group};

/// The most bytes of row bodies in one kind 6 piece, and of batches in one
/// read-back's answer: 1 MiB, as `io`'s reader gives them.
pub const PIECE: u64 = 1 << 20;

/// What one group's log holds, as the journal's rows give it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GroupLog {
    /// Each index held: its term, and its row's chain number.
    pub entries: BTreeMap<u64, (u64, u64)>,
    /// The hard state: the term, the vote and the commit index.
    pub hard: (u64, u64, u64),
}

impl GroupLog {
    /// Takes in one row of the group, in chain order: a cut drops its
    /// tail, an entry is held, a hard state is the hard state.
    pub fn take(&mut self, row: &Row) {
        match &row.body {
            RowBody::Cut { from } => {
                let _ = self.entries.split_off(from);
            }
            RowBody::Entry { index, term, .. } | RowBody::Member { index, term, .. } => {
                let _ = self.entries.split_off(index);
                self.entries.insert(*index, (*term, row.chain));
            }
            RowBody::Hard { term, vote, commit } => self.hard = (*term, *vote, *commit),
        }
    }
}

/// Each group's log, by resource and group.
pub type Logs = BTreeMap<([u8; 16], u16), GroupLog>;

/// A flush under way: the last chain number it covers, and the tick it
/// lands at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Flush {
    covers: u64,
    lands: u32,
}

/// The row of the first batch a restore of `resource` applies whose chain
/// number `fresh` takes, read from its rows as Node's restore reads them
/// (`consensus::Drive::boot`): for each of the resource's two groups, in
/// chain order, its commit the highest a hard state gave, a cut drops the
/// entries from its index, and an entry at or below the commit is applied.
/// Its chain number; none when the restore applies no such batch. The fault
/// seed's rot (spec/SHELL.md 5.1).
#[must_use]
pub fn first_applied(rows: &[Row], resource: [u8; 16], fresh: impl Fn(u64) -> bool) -> Option<u64> {
    // Each group's commit, and its entries above the last applied: index,
    // chain number, and whether it holds a batch.
    type Above = Vec<(u64, u64, bool)>;
    let mut groups: [(u64, Above); 2] = [(0, Vec::new()), (0, Vec::new())];
    for row in rows.iter().filter(|r| r.group.resource == resource && r.group.group < 2) {
        let g = &mut groups[ix64(u64::from(row.group.group))];
        match &row.body {
            RowBody::Hard { commit, .. } => g.0 = g.0.max(*commit),
            RowBody::Cut { from } => g.1.retain(|e| e.0 < *from),
            RowBody::Entry { index, batch, .. } => g.1.push((*index, row.chain, !batch.is_empty())),
            RowBody::Member { index, .. } => g.1.push((*index, row.chain, false)),
        }
        let commit = g.0;
        let applied = g.1.iter().take_while(|e| e.0 <= commit).count();
        if let Some(e) = g.1.drain(..applied).find(|e| e.2 && fresh(e.1)) {
            return Some(e.1);
        }
    }
    None
}

/// One server's disk.
#[derive(Debug, Default)]
pub struct Disk {
    /// The logs as written, and as the landed flushes cover them.
    pub written: Logs,
    pub flushed: Logs,
    /// The last chain number written.
    last: u64,
    /// The last chain number a landed flush covers.
    durable: u64,
    flush: Option<Flush>,
    /// Whether one more flush was asked while one was under way.
    again: bool,
    /// The flushes started this seed, which name each one's draw.
    count: u64,
    /// The restores waiting for the mark, in the order asked: each its
    /// thread, the chain number the mark must reach, and what it asks.
    waiting: Vec<Asked>,
    /// The tables this disk was told to free (spec/DROP.md 4): none of
    /// their rows is written again (`dropped-freed`).
    freed: BTreeSet<[u8; 16]>,
}

/// A restore a kernel thread asked: the thread, the chain number the
/// durable mark must reach before it is answered, and what it asks.
pub type Asked = (u32, u64, Restore);

impl Disk {
    /// The last chain number a landed flush covers.
    #[must_use]
    pub const fn durable(&self) -> u64 {
        self.durable
    }

    /// The last chain number written.
    #[must_use]
    pub const fn last(&self) -> u64 {
        self.last
    }

    /// Whether a flush is under way or asked, or a restore waits: the
    /// disk is not still.
    #[must_use]
    pub fn busy(&self) -> bool {
        self.flush.is_some() || self.again || !self.waiting.is_empty()
    }

    /// A crash: the flush under way and every row past the last landed
    /// flush are lost, and the next life starts there.
    pub fn crash(&mut self) {
        self.flush = None;
        self.again = false;
        self.waiting.clear();
        self.written = self.flushed.clone();
        self.last = self.durable;
    }

    /// A server start of a shared root, its first row `first`: none of the
    /// lives before is its own (`full_root.rs`).
    pub(crate) fn begin(&mut self, first: u64) {
        *self = Disk { last: first - 1, durable: first - 1, count: self.count, ..Disk::default() };
    }

    /// Whether a flush is under way.
    pub(crate) const fn flushing(&self) -> bool {
        self.flush.is_some()
    }

    /// Rows a step handed out, written.
    pub fn wrote(&mut self, rows: &[Row]) {
        for row in rows {
            assert!(
                !self.freed.contains(&row.group.resource),
                "monitor: dropped-freed: a row of group {} is written to a table freed here",
                row.group.group
            );
            self.written.entry((row.group.resource, row.group.group)).or_default().take(row);
            self.last = row.chain;
        }
    }

    /// The table `id` is freed here: its logs go.
    pub(crate) fn free(&mut self, id: [u8; 16]) {
        self.freed.insert(id);
        self.written.retain(|g, _| g.0 != id);
        self.flushed.retain(|g, _| g.0 != id);
    }

    /// A flush is asked at tick `now`: one starts, landing `ticks` later,
    /// when none is under way, and gives the chain number it covers; else
    /// one more is asked, and none is given.
    pub fn ask(&mut self, now: u32, ticks: u32) -> Option<u64> {
        if self.flush.is_some() {
            self.again = true;
            return None;
        }
        self.flush = Some(Flush { covers: self.last, lands: now + ticks });
        self.again = false;
        self.count += 1;
        Some(self.last)
    }

    /// Whether a flush asked meanwhile waits to start.
    #[must_use]
    pub const fn again(&self) -> bool {
        self.again && self.flush.is_none()
    }

    /// The flushes started this seed.
    #[must_use]
    pub const fn count(&self) -> u64 {
        self.count
    }

    /// At tick `now`, the flush under way lands if its time has come: the
    /// rows it covers join the flushed logs, read from `journal`. Gives
    /// the chain number it covers.
    pub fn land(&mut self, now: u32, journal: &Journal) -> Option<u64> {
        let f = self.flush.filter(|f| f.lands <= now)?;
        self.flush = None;
        for chain in self.durable + 1..=f.covers {
            let row = journal.node_row(chain).expect("full: a flush covers rows the journal holds");
            if self.freed.contains(&row.group.resource) {
                continue;
            }
            self.flushed.entry((row.group.resource, row.group.group)).or_default().take(&row);
        }
        self.durable = self.durable.max(f.covers);
        // One asked again with nothing written since: no flush to start.
        self.again &= self.last > self.durable;
        Some(f.covers)
    }

    /// A restore a Node asked waits for the mark to reach `upto`.
    pub fn restore(&mut self, thread: u32, upto: u64, r: Restore) {
        self.waiting.push((thread, upto, r));
    }

    /// Whether a restore waits for a mark that no flush under way or asked
    /// will give: its caller starts one (spec/SHELL.md 2.5).
    #[must_use]
    pub fn owed(&self) -> bool {
        let reach = self.flush.map_or(self.durable, |f| f.covers.max(self.durable));
        let most = if self.again { self.last } else { reach };
        self.waiting.iter().any(|r| r.1 > most)
    }

    /// The restores the durable mark now covers, in the order asked.
    pub fn ready(&mut self) -> Vec<Asked> {
        let d = self.durable;
        let (go, wait): (Vec<Asked>, Vec<Asked>) = self.waiting.drain(..).partition(|r| r.1 <= d);
        self.waiting = wait;
        go
    }

    /// A read-back's answer from the rows written (a reader sees what the
    /// page cache holds): the group's entries from its first to its last
    /// as the journal holds them after its cut rows, and, when their
    /// batches pass [`PIECE`], the top part, whole entries ending at the
    /// last, one at least. None when the log does not hold every index
    /// asked: the next tick asks again.
    #[must_use]
    pub fn back(&self, b: &Back, row: impl Fn(u64) -> Option<Row>) -> Option<Vec<Row>> {
        let log = self.written.get(&(b.group.resource, b.group.group))?;
        let mut out: Vec<Row> = Vec::new();
        let mut bytes = 0u64;
        for index in (b.first..=b.last).rev() {
            let &(_, chain) = log.entries.get(&index)?;
            let row = Row { chain, ..row(chain)? };
            let batch = row.entry().map_or(0, |e| len64(e.2));
            if !out.is_empty() && bytes + batch > PIECE {
                break;
            }
            bytes += batch;
            out.push(row);
        }
        out.reverse();
        (!out.is_empty()).then_some(out)
    }
}

/// One piece of a restore's answer (tape kind 6): its first and last chain
/// numbers, whether it is the last, and its rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Piece {
    pub first: u64,
    pub last: u64,
    pub end: Ends,
    pub rows: Vec<Row>,
}

/// A row's body length in the journal's bytes (SHAPES 6.3).
fn body_len(row: &Row) -> u64 {
    row.bytes() - u64::from(wire::journal::ROW_HEAD)
}

/// Rows in kind 6's pieces, as `io`'s reader cuts them: at most `cap` bytes
/// of bodies a piece, one row at least, the last marked.
#[must_use]
pub fn pieces(rows: Vec<Row>, cap: u64) -> Vec<Piece> {
    let mut out: Vec<Piece> = Vec::new();
    let mut bytes = 0u64;
    for row in rows {
        let len = body_len(&row);
        match out.last_mut() {
            Some(p) if bytes + len <= cap => {
                p.last = row.chain;
                p.rows.push(row);
                bytes += len;
            }
            _ => {
                bytes = len;
                out.push(Piece { first: row.chain, last: row.chain, end: Ends::More, rows: alloc::vec![row] });
            }
        }
    }
    if let Some(p) = out.last_mut() {
        p.end = Ends::Last;
    }
    out
}

/// A group's rows in kind 6's pieces, as `io`'s reader cuts them under
/// `group` (spec/SHELL.md 2.15): [`pieces`], which tile the chain numbers
/// from `first` to `to`, each from one past the last one's end and to its
/// last row, the last to `to`. No row: one piece of none.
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
        None => out.push(Piece { first, last: to, end: Ends::Last, rows: Vec::new() }),
    }
    out
}

/// How many ticks of 1 ms a flush takes: one, or, on a configuration that
/// draws them (`disk`), one of E-01's 1,000 one-writer quantiles, drawn
/// uniformly by the world's own stream of the seed, the server and the
/// flush's count, rounded up to whole ticks.
#[must_use]
pub fn flush_ticks(e01: bool, seed: u64, server: u32, count: u64) -> u32 {
    if !e01 {
        return 1;
    }
    let draw = mix(mix(mix(seed ^ 0xf1u64.wrapping_shl(56)) ^ u64::from(server)) ^ count);
    let us10 = E01_US10[ix64(draw % len64(&E01_US10))];
    us10.div_ceil(10_000)
}

/// Where the spans' draws come from: `mix(seed ^ SPANS)`.
const SPANS: u64 = 0x7368_6f72_745f_6469;

/// The reserve's size each post gives: the journal's segment, 64 MiB
/// (spec/HEAL.md 2.11, "The reserve's size").
pub const RESERVE: u64 = 64 << 20;

/// A disk's free space outside every span: 1 TiB.
pub const ROOMY: u64 = 1 << 40;

/// How long after a span its server may still refuse a write `disk-full`,
/// in ms: room for a post to reach its thread and a refusal to come back
/// to the front.
pub const AFTER: u32 = 100;

/// A span of a disk run short: from tick `from` up to, not with, `to`, its
/// free space `free` bytes at first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub from: u32,
    pub to: u32,
    pub free: u64,
}

/// A kernel thread's last post and its rows' bytes written since.
#[derive(Clone, Copy, Debug, Default)]
struct View {
    /// The free space posted, the count of threads and the disk's
    /// snapshot room it named.
    posted: Option<(u64, u32, u64)>,
    wrote: u64,
}

/// A seed's disks: each machine's spans, the bytes its server wrote in
/// each, and each kernel thread's view by its server, life and thread.
#[derive(Debug, Default)]
pub struct Disks {
    spans: Vec<Vec<Span>>,
    used: BTreeMap<(u32, u32), u64>,
    views: BTreeMap<(u32, u32, u32), View>,
}

/// Tape 26, one post: the free space, the thread's rows written since its
/// last, the reserve's size, the threads that hold groups and the disk's
/// snapshot room.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Post {
    free: u64,
    written: u64,
    threads: u32,
    room: u64,
}

impl Post {
    /// The post as Node takes it.
    pub(crate) const fn input(self) -> NodeIn<'static> {
        NodeIn::Free {
            free: self.free,
            written: self.written,
            reserve: RESERVE,
            threads: self.threads,
            room: self.room,
        }
    }
}

impl Disks {
    /// The spans of `seed` for `cfg`'s machines: none but on `short`.
    #[must_use]
    pub fn plan(cfg: &FullConfig, seed: u64) -> Disks {
        let mut d = Disks::default();
        if cfg.changes != Changes::Short {
            return d;
        }
        let mut rng = Rng::new(mix(seed ^ SPANS));
        for _ in 0..cfg.servers {
            let mut spans = Vec::new();
            for _ in 0..rng.below(3) {
                let from = 20 + rng.below(360);
                let to = from + 20 + rng.below(200);
                let free = if rng.chance(500) { RESERVE + u64::from(rng.below(4 << 20)) } else { 0 };
                spans.push(Span { from, to, free });
            }
            d.spans.push(spans);
        }
        d
    }

    /// Machine `server`'s spans.
    #[must_use]
    pub fn spans(&self, server: u32) -> &[Span] {
        self.spans.get(ix(server)).map_or(&[], Vec::as_slice)
    }

    /// The free space of machine `server`'s disk at tick `now`: its first
    /// span's there, less the rows written in it, else [`ROOMY`].
    #[must_use]
    pub fn free(&self, server: u32, now: u32) -> u64 {
        self.span(server, now)
            .map_or(ROOMY, |(k, s)| s.free.saturating_sub(self.used.get(&(server, k)).map_or(0, |u| *u)))
    }

    /// Machine `server`'s first span at tick `now`, by its place.
    fn span(&self, server: u32, now: u32) -> Option<(u32, &Span)> {
        (0..).zip(self.spans(server)).find(|(_, s)| s.from <= now && now < s.to)
    }

    /// Whether machine `server`'s disk was in a span within the last
    /// [`AFTER`] ms at tick `now`.
    #[must_use]
    pub fn lately(&self, server: u32, now: u32) -> bool {
        self.spans(server).iter().any(|s| s.from <= now && now < s.to + AFTER)
    }
}

/// Whether ask `a` is a write with a change that is not a remove: data,
/// which a short disk refuses (`journal.15`), read apart from the kernel's
/// door for `disk-full` (1).
pub(crate) fn data(a: &Ask<'_>) -> bool {
    let set = |w: &Write<'_>| w.change.ty() != Type::Remove;
    match a.item {
        Some(Item::Write(w)) if a.kind == AskKind::Write => set(&w) || w.more().any(|m| m.is_ok_and(|m| set(&m))),
        _ => false,
    }
}

impl FullWorld {
    /// A thread's own mark, for a flush that covers the rows to chain
    /// number `covers`, if it rose since the last one it was given.
    pub(crate) fn post(&mut self, server: u32, thread: u32, covers: u64) {
        let s = &mut self.servers[ix(server)];
        let own = s.lives.last().expect("a server up has a life")[ix(thread)].through(covers);
        let t = &mut s.threads[ix(thread)];
        if own > t.posted {
            t.posted = own;
            t.queue.push_back(In::Durable { own });
        }
    }

    /// A flush asked: one starts, its ticks drawn, when none is under way;
    /// else one more is asked.
    pub(crate) fn start_flush(&mut self, server: u32, out: &mut Out<'_, Msg>) {
        let k = ix(server);
        let ticks = flush_ticks(self.cfg.e01, self.seed, server, self.store[k].count());
        if let Some(covers) = self.store[k].ask(self.now, ticks) {
            self.root_writes(server);
            self.counters.flushes += 1;
            out.trace.u8(T_FLUSH);
            out.trace.varint(u64::from(server));
            out.trace.varint(covers);
            out.trace.varint(u64::from(ticks));
        }
    }

    /// At a server's tick, before its `Tick`: the flush under way lands if
    /// its time has come, each thread with rows it covers is given its own
    /// mark, a flush asked meanwhile starts, and the restores the mark now
    /// covers are answered.
    pub(crate) fn land(&mut self, server: u32, out: &mut Out<'_, Msg>) {
        let k = ix(server);
        let Some(covers) = self.store[k].land(self.now, &self.journals[k]) else { return };
        out.trace.u8(T_LANDED);
        out.trace.varint(u64::from(server));
        out.trace.varint(covers);
        // On a shared root, the look before the marks (spec/DISK.md 2.5).
        let marks = self.drawn_order(server);
        if self.root.dials.mark_first {
            marks.iter().for_each(|&t| self.post(server, t, covers));
        }
        if !self.root_lands(server, covers) {
            return;
        }
        marks.iter().for_each(|&t| self.post(server, t, covers));
        if self.root.on {
            self.root_looked(server);
            self.root_serve(server, self.now);
            self.root_filed(server);
        }
        if self.store[k].again() || self.store[k].owed() {
            self.start_flush(server, out);
        }
        self.serve_restores(server, out);
    }

    /// The restores the durable mark covers, answered as `io`'s reader
    /// answers them: every row from chain 1 to the restore's last, in kind
    /// 6's pieces, into its thread's queue. One that names its group (under
    /// `group`) is given that group's rows alone, in pieces that tile the
    /// chain numbers.
    pub(crate) fn serve_restores(&mut self, server: u32, out: &mut Out<'_, Msg>) {
        if self.root.on {
            return self.root_restores(server, out);
        }
        let k = ix(server);
        for (thread, upto, r) in self.store[k].ready() {
            let mine = |row: &Row| r.group.is_none_or(|group| row.group == Group { resource: r.resource, group });
            let read = |j: &Journal| -> Vec<Row> {
                let rows = j.rows_to(upto).expect("full: a restore's rows are all in the journal");
                rows.into_iter().filter(mine).collect()
            };
            // The fault seed's rot: the first batch a restore applies goes
            // bad as the disk reads it.
            if self.rot.armed(server) {
                let rows = read(&self.journals[k]);
                let chain = first_applied(&rows, r.resource, |c| self.rot.unread(c));
                let _ = self.rot.restore(server, chain, &mut self.journals[k]);
                match r.group {
                    None => self.rot.read_to(server, upto),
                    Some(_) => rows.iter().for_each(|row| self.rot.read(server, row.chain)),
                }
            }
            let rows = read(&self.journals[k]);
            let ps = if r.group.is_none() { pieces(rows, PIECE) } else { spread(rows, PIECE, 1, upto) };
            self.restored(server, thread, (&r, upto), ps, out);
        }
    }

    /// The pieces of the restore `r`, read to `upto`, into its thread's queue.
    pub(crate) fn restored(
        &mut self,
        server: u32,
        thread: u32,
        (r, upto): (&Restore, u64),
        ps: Vec<Piece>,
        out: &mut Out<'_, Msg>,
    ) {
        out.trace.u8(T_RESTORE);
        out.trace.varint(u64::from(server));
        out.trace.varint(upto);
        out.trace.varint(len64(&ps));
        self.counters.restores += 1;
        for p in ps {
            self.servers[ix(server)].threads[ix(thread)].queue.push_back(In::Boot(r.named(), p));
        }
    }

    /// At a server's tick, after the marks it lands: each kernel thread of the
    /// life its post, when one is due. Under `one` the life's thread holds
    /// the groups; under `group` and `shared` each thread but the front.
    pub(crate) fn post_free(&mut self, server: u32) {
        if self.cfg.changes != Changes::Short {
            return;
        }
        let free = self.machines.disks.free(server, self.now);
        let s = &mut self.servers[ix(server)];
        let n = len32(&s.threads);
        let threads = if self.setting == Setting::One { 1 } else { n.saturating_sub(1).max(1) };
        // The world writes a step's rows at once, so each thread's room as
        // its last step left it is what `io` holds from its last buffer.
        let room = s.threads.iter().map(|t| t.node.snapshot_room()).max().unwrap_or(0);
        for (thread, t) in (0..n).zip(&mut s.threads) {
            let v = self.machines.disks.views.entry((server, s.life, thread)).or_default();
            let due = |(was, told, had): (u64, u32, u64)| {
                told != threads || had != room || kernel::full::drifted(was, free, v.wrote, threads)
            };
            if v.posted.is_some_and(|p| !due(p)) {
                continue;
            }
            v.posted = Some((free, threads, room));
            let written = core::mem::take(&mut v.wrote);
            t.queue.push_back(In::Free(Post { free, written, threads, room }));
        }
    }

    /// The rows a step of `thread` handed the disk, written at once: their
    /// bytes count against the thread's view until its next post, and
    /// against the span the disk is in.
    pub(crate) fn wrote(&mut self, server: u32, thread: u32, rows: &[Row]) {
        if self.cfg.changes != Changes::Short || rows.is_empty() {
            return;
        }
        let bytes = rows.iter().map(Row::bytes).sum::<u64>();
        let life = self.servers[ix(server)].life;
        let d = &mut self.machines.disks;
        d.views.entry((server, life, thread)).or_default().wrote += bytes;
        if let Some((k, _)) = d.span(server, self.now) {
            *d.used.entry((server, k)).or_default() += bytes;
        }
    }

    /// `disk-full` (2) and (3), after a step of `server` that sent a
    /// refusal `disk-full` it judged.
    pub(crate) fn disk_full(&mut self, server: u32) {
        if core::mem::take(&mut self.monitor.disk_full) == 0 {
            return;
        }
        assert!(
            self.machines.disks.lately(server, self.now),
            "monitor: disk-full: server {server} refused a write disk-full at tick {}, its disk out of every span for {AFTER} ms or more",
            self.now
        );
    }
}

/// E-01's one-writer flush times (`fdatasync` alone, 4 KiB appends, ext4):
/// its 1,000 quantiles, q = (i + 0.5) / 1000, in tenths of a microsecond,
/// from `fdatasync-1w-cdf.txt` of experiment E-01 (docs/v5-space, on the
/// design branch).
pub const E01_US10: [u32; 1000] = [
    1072, 1088, 1097, 1105, 1111, 1117, 1123, 1128, 1134, 1139, 1144, 1149, 1153, 1157, 1162, 1166, 1169, 1173, 1177,
    1180, 1184, 1188, 1191, 1194, 1197, 1199, 1202, 1205, 1208, 1211, 1214, 1216, 1218, 1221, 1224, 1226, 1228, 1231,
    1233, 1235, 1238, 1240, 1242, 1244, 1247, 1249, 1251, 1254, 1256, 1258, 1260, 1262, 1264, 1266, 1268, 1270, 1272,
    1274, 1276, 1278, 1281, 1282, 1284, 1286, 1288, 1290, 1292, 1294, 1295, 1297, 1299, 1300, 1302, 1304, 1306, 1307,
    1309, 1310, 1312, 1314, 1315, 1317, 1318, 1320, 1321, 1322, 1324, 1326, 1327, 1328, 1330, 1331, 1332, 1334, 1335,
    1336, 1338, 1339, 1340, 1341, 1343, 1344, 1345, 1346, 1348, 1349, 1350, 1351, 1353, 1354, 1355, 1356, 1357, 1359,
    1360, 1361, 1362, 1363, 1364, 1366, 1367, 1368, 1369, 1370, 1371, 1373, 1374, 1375, 1376, 1377, 1378, 1379, 1380,
    1382, 1383, 1384, 1385, 1386, 1387, 1388, 1389, 1391, 1391, 1392, 1393, 1395, 1396, 1397, 1398, 1399, 1400, 1401,
    1402, 1403, 1403, 1404, 1405, 1406, 1407, 1408, 1409, 1410, 1411, 1412, 1412, 1413, 1414, 1415, 1416, 1417, 1418,
    1419, 1420, 1421, 1421, 1422, 1423, 1424, 1425, 1426, 1427, 1428, 1429, 1430, 1431, 1431, 1432, 1433, 1434, 1435,
    1436, 1436, 1437, 1438, 1439, 1440, 1441, 1441, 1442, 1443, 1444, 1445, 1446, 1447, 1447, 1448, 1449, 1450, 1451,
    1452, 1453, 1453, 1454, 1455, 1456, 1457, 1458, 1458, 1459, 1460, 1461, 1462, 1463, 1464, 1464, 1465, 1466, 1467,
    1468, 1469, 1470, 1470, 1471, 1472, 1473, 1474, 1475, 1476, 1476, 1477, 1478, 1479, 1480, 1481, 1482, 1482, 1483,
    1484, 1485, 1486, 1487, 1488, 1489, 1490, 1491, 1492, 1493, 1494, 1494, 1495, 1496, 1497, 1498, 1499, 1500, 1501,
    1502, 1503, 1504, 1505, 1506, 1507, 1508, 1509, 1510, 1511, 1512, 1512, 1514, 1515, 1516, 1517, 1518, 1519, 1520,
    1521, 1522, 1523, 1524, 1525, 1526, 1527, 1528, 1529, 1530, 1531, 1532, 1533, 1534, 1535, 1536, 1537, 1538, 1539,
    1540, 1541, 1543, 1544, 1545, 1546, 1547, 1548, 1549, 1550, 1552, 1553, 1554, 1555, 1556, 1557, 1558, 1559, 1561,
    1562, 1563, 1564, 1566, 1567, 1568, 1569, 1570, 1572, 1573, 1574, 1575, 1576, 1578, 1579, 1580, 1582, 1583, 1584,
    1585, 1586, 1588, 1589, 1590, 1591, 1593, 1594, 1595, 1597, 1598, 1599, 1600, 1601, 1603, 1604, 1605, 1607, 1608,
    1609, 1610, 1612, 1613, 1614, 1616, 1617, 1618, 1620, 1621, 1623, 1624, 1625, 1627, 1628, 1629, 1631, 1632, 1633,
    1635, 1636, 1637, 1639, 1640, 1642, 1643, 1645, 1646, 1647, 1649, 1650, 1651, 1653, 1654, 1656, 1657, 1658, 1660,
    1661, 1662, 1664, 1665, 1666, 1668, 1669, 1671, 1672, 1673, 1675, 1676, 1678, 1679, 1680, 1682, 1683, 1684, 1686,
    1687, 1689, 1690, 1692, 1693, 1694, 1696, 1697, 1699, 1700, 1702, 1703, 1705, 1706, 1707, 1708, 1710, 1711, 1713,
    1714, 1715, 1717, 1718, 1719, 1721, 1722, 1723, 1725, 1726, 1728, 1729, 1730, 1731, 1733, 1734, 1735, 1737, 1738,
    1739, 1740, 1742, 1743, 1744, 1746, 1747, 1748, 1749, 1751, 1752, 1753, 1754, 1756, 1757, 1758, 1759, 1760, 1762,
    1763, 1764, 1765, 1767, 1768, 1769, 1770, 1771, 1772, 1774, 1775, 1776, 1777, 1778, 1779, 1781, 1782, 1783, 1784,
    1785, 1786, 1787, 1788, 1790, 1791, 1792, 1793, 1794, 1796, 1797, 1798, 1799, 1800, 1802, 1803, 1804, 1805, 1806,
    1807, 1808, 1810, 1811, 1812, 1813, 1814, 1815, 1817, 1818, 1819, 1820, 1821, 1822, 1823, 1824, 1825, 1826, 1827,
    1828, 1829, 1831, 1832, 1833, 1834, 1835, 1836, 1837, 1838, 1839, 1841, 1842, 1843, 1844, 1845, 1846, 1848, 1849,
    1850, 1851, 1852, 1853, 1854, 1856, 1857, 1858, 1859, 1860, 1861, 1863, 1864, 1865, 1866, 1867, 1868, 1869, 1871,
    1872, 1873, 1874, 1875, 1876, 1878, 1879, 1880, 1881, 1882, 1884, 1885, 1886, 1887, 1889, 1890, 1891, 1892, 1894,
    1895, 1896, 1898, 1899, 1900, 1901, 1903, 1904, 1905, 1907, 1908, 1909, 1911, 1912, 1913, 1914, 1916, 1917, 1919,
    1920, 1921, 1923, 1924, 1925, 1927, 1928, 1930, 1931, 1932, 1934, 1935, 1937, 1938, 1939, 1941, 1942, 1944, 1945,
    1947, 1948, 1950, 1951, 1952, 1954, 1955, 1957, 1958, 1960, 1961, 1963, 1964, 1966, 1967, 1968, 1970, 1971, 1973,
    1974, 1976, 1977, 1979, 1981, 1982, 1984, 1985, 1987, 1988, 1990, 1991, 1993, 1995, 1996, 1998, 1999, 2001, 2002,
    2004, 2005, 2007, 2009, 2010, 2012, 2014, 2015, 2017, 2019, 2020, 2022, 2024, 2025, 2027, 2029, 2030, 2032, 2033,
    2035, 2037, 2038, 2040, 2041, 2043, 2045, 2046, 2048, 2050, 2051, 2053, 2055, 2056, 2058, 2060, 2061, 2063, 2065,
    2066, 2068, 2069, 2071, 2073, 2074, 2076, 2078, 2079, 2081, 2083, 2085, 2086, 2088, 2090, 2092, 2094, 2095, 2097,
    2099, 2101, 2103, 2105, 2107, 2108, 2110, 2112, 2114, 2116, 2118, 2120, 2121, 2123, 2125, 2127, 2129, 2131, 2133,
    2135, 2136, 2138, 2141, 2143, 2145, 2147, 2149, 2150, 2153, 2155, 2157, 2159, 2161, 2163, 2165, 2167, 2169, 2171,
    2174, 2176, 2178, 2180, 2182, 2185, 2187, 2189, 2191, 2194, 2196, 2199, 2201, 2204, 2206, 2208, 2211, 2214, 2216,
    2218, 2221, 2223, 2226, 2228, 2230, 2233, 2236, 2239, 2241, 2244, 2247, 2249, 2253, 2256, 2258, 2261, 2264, 2266,
    2270, 2273, 2275, 2278, 2281, 2284, 2287, 2291, 2294, 2297, 2300, 2304, 2307, 2310, 2314, 2317, 2321, 2324, 2328,
    2331, 2334, 2338, 2342, 2345, 2349, 2353, 2356, 2360, 2364, 2368, 2372, 2376, 2380, 2384, 2388, 2392, 2396, 2401,
    2405, 2409, 2414, 2418, 2423, 2427, 2431, 2436, 2441, 2446, 2450, 2455, 2460, 2465, 2470, 2475, 2481, 2486, 2492,
    2497, 2503, 2508, 2514, 2519, 2525, 2531, 2537, 2543, 2549, 2555, 2561, 2567, 2573, 2579, 2585, 2591, 2599, 2606,
    2612, 2619, 2626, 2633, 2640, 2647, 2655, 2662, 2669, 2677, 2684, 2691, 2698, 2706, 2714, 2721, 2728, 2736, 2744,
    2752, 2760, 2768, 2776, 2785, 2792, 2801, 2809, 2817, 2825, 2833, 2841, 2849, 2858, 2867, 2877, 2886, 2896, 2905,
    2913, 2922, 2931, 2940, 2950, 2960, 2969, 2978, 2988, 2998, 3008, 3018, 3029, 3039, 3051, 3062, 3071, 3083, 3093,
    3104, 3116, 3127, 3139, 3150, 3163, 3176, 3190, 3202, 3215, 3230, 3243, 3255, 3271, 3286, 3300, 3314, 3329, 3344,
    3359, 3374, 3391, 3409, 3425, 3443, 3461, 3479, 3501, 3520, 3540, 3561, 3583, 3607, 3632, 3657, 3684, 3713, 3740,
    3770, 3806, 3841, 3877, 3914, 3951, 3992, 4034, 4082, 4136, 4198, 4258, 4323, 4395, 4469, 4552, 4650, 4754, 4873,
    5020, 5189, 5392, 5624, 5884, 6181, 6610, 7130, 7922, 9202, 11_896, 24_980,
];

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    use wire::frame;
    use wire::tape::Group;

    const G: Group = Group { resource: [3; 16], group: 1 };

    fn entry(chain: u64, index: u64, term: u64, batch: &[u8]) -> Row {
        Row { chain, group: G, body: RowBody::Entry { index, term, batch: batch.to_vec() } }
    }

    fn hard(chain: u64, term: u64, commit: u64) -> Row {
        Row { chain, group: G, body: RowBody::Hard { term, vote: 0, commit } }
    }

    /// A journal of one life holding `rows`.
    fn journal(rows: &[Row]) -> Journal {
        let mut j = Journal::default();
        j.segment_at(1, [1; 16], 1);
        for r in rows {
            j.put_node_row(r);
        }
        j
    }

    #[test]
    fn a_log_takes_entries_cuts_and_hard_states_in_chain_order() {
        let mut l = GroupLog::default();
        for r in [entry(1, 1, 1, b"a"), entry(2, 2, 1, b"b"), entry(3, 3, 1, b"c"), hard(4, 1, 2)] {
            l.take(&r);
        }
        l.take(&Row { chain: 5, group: G, body: RowBody::Cut { from: 3 } });
        l.take(&entry(6, 3, 2, b"d"));
        assert_eq!(l.entries.into_iter().collect::<Vec<_>>(), [(1, (1, 1)), (2, (1, 2)), (3, (2, 6))]);
        assert_eq!(l.hard, (1, 0, 2));
        let mut l = GroupLog::default();
        l.take(&entry(1, 1, 1, b"a"));
        l.take(&entry(2, 2, 1, b"b"));
        l.take(&entry(3, 2, 2, b"c"));
        assert_eq!(l.entries.keys().copied().collect::<Vec<_>>(), [1, 2], "an entry replaces the tail from its index");
    }

    /// A flush covers the rows written before it starts and lands after its
    /// ticks; one asked meanwhile starts at the landing; a crash loses the
    /// flush under way and the rows past the last landed.
    #[test]
    fn a_flush_lands_after_its_ticks_and_a_crash_loses_what_it_did_not_cover() {
        let rows = [entry(1, 1, 1, b"a"), entry(2, 2, 1, b"b"), entry(3, 3, 1, b"c")];
        let j = journal(&rows);
        let mut d = Disk::default();
        d.wrote(&rows[..1]);
        assert_eq!(d.ask(10, 1), Some(1));
        d.wrote(&rows[1..2]);
        assert_eq!(d.ask(10, 1), None, "one more asked");
        assert_eq!(d.land(10, &j), None, "not yet");
        assert_eq!(d.land(11, &j), Some(1));
        assert!(d.again(), "the one asked meanwhile waits to start");
        assert_eq!(d.durable(), 1);
        assert_eq!(d.ask(11, 1), Some(2));
        d.wrote(&rows[2..]);
        assert_eq!(d.flushed[&(G.resource, G.group)].entries.len(), 1);
        assert_eq!(d.written[&(G.resource, G.group)].entries.len(), 3);
        d.crash();
        assert_eq!((d.durable(), d.last(), d.busy()), (1, 1, false));
        assert_eq!(d.written, d.flushed, "what was written and not flushed is lost");
        assert_eq!(d.land(20, &j), None, "the flush under way is lost");
        assert_eq!(d.count(), 2);
    }

    /// A restore waits for the mark, and one no flush would reach is owed
    /// a flush.
    #[test]
    fn a_restore_waits_for_its_mark() {
        let rows = [entry(1, 1, 1, b"a"), entry(2, 2, 1, b"b")];
        let j = journal(&rows);
        let mut d = Disk::default();
        d.wrote(&rows);
        let r = || Restore { resource: G.resource, last: 2, group: None, anew: true };
        d.restore(0, 2, r());
        assert!(d.owed() && d.ready().is_empty());
        assert_eq!(d.ask(0, 1), Some(2));
        assert!(!d.owed());
        assert_eq!(d.land(1, &j), Some(2));
        assert_eq!(d.ready(), [(0, 2, r())]);
        assert!(!d.busy());
    }

    /// A read-back's answer is the log's entries from its first to its
    /// last, or the top part of them past a piece's room.
    #[test]
    fn a_read_back_gives_the_top_part_ending_at_its_last() {
        let big = vec![7u8; 600 << 10];
        let rows = [entry(1, 1, 1, &big), entry(2, 2, 1, b"b"), entry(3, 3, 1, &big), entry(4, 4, 1, b"")];
        let j = journal(&rows);
        let mut d = Disk::default();
        d.wrote(&rows);
        let b = Back { group: G, voter: 1, first: 1, last: 4 };
        let got = d.back(&b, |c| j.node_row(c)).unwrap();
        let got: Vec<(u64, u64)> = got.iter().map(|r| (r.entry().unwrap().0, r.chain)).collect();
        assert_eq!(got, [(2, 2), (3, 3), (4, 4)], "the top part under 1 MiB");
        let b = Back { group: G, voter: 1, first: 4, last: 5 };
        assert_eq!(d.back(&b, |c| j.node_row(c)), None, "an index not held");
    }

    #[test]
    fn pieces_hold_a_mib_of_bodies_and_one_row_at_least() {
        let big = vec![1u8; (1 << 20) - 17];
        let rows = vec![entry(1, 1, 1, b"a"), entry(2, 2, 1, &big), hard(3, 1, 2), entry(4, 3, 1, &big)];
        let p = pieces(rows, PIECE);
        let spans: Vec<(u64, u64, bool)> = p.iter().map(|p| (p.first, p.last, p.end == Ends::Last)).collect();
        assert_eq!(spans, [(1, 1, false), (2, 2, false), (3, 3, false), (4, 4, true)]);
        assert!(pieces(Vec::new(), PIECE).is_empty());
    }

    #[test]
    fn a_flush_takes_one_tick_or_an_e01_draw() {
        assert_eq!(flush_ticks(false, 1, 0, 0), 1);
        let ticks: Vec<u32> = (0..10_000).map(|c| flush_ticks(true, 1, 0, c)).collect();
        assert!(ticks.iter().all(|&t| (1..=3).contains(&t)));
        assert!(ticks.iter().any(|&t| t > 1), "the tail draws past one tick");
        assert_eq!(flush_ticks(true, 1, 0, 5), flush_ticks(true, 1, 0, 5), "a draw is the seed's");
        assert_eq!(E01_US10.iter().filter(|&&v| v > 10_000).count(), 2);
        assert!(E01_US10.windows(2).all(|w| w[0] <= w[1]));
    }

    /// Whether an `ASK` whose writes are a set or a remove, by `sets`, is
    /// data, as `disk-full` (1) reads it.
    fn data_of(sets: &[bool]) -> bool {
        let head = wire::ask::AskHead {
            ask: 1,
            kind: AskKind::Write,
            resource: [7; 16],
            check: None,
            stream: 1 << 40,
            number: 1,
            floor: 1,
            copy: 0,
            call_id: 1,
            time_left: 40,
            before: 0,
            stage: 0,
            path: wire::ask::NO_PATH,
            count: len64(sets),
        };
        let mut m = Vec::new();
        let at = wire::ask::begin_ask(&mut m, &head);
        let mut v = Vec::new();
        wire::value::put_value(&mut v, &wire::value::Value::Int(1));
        for (part, &set) in ["p0", "p1", "p2"].iter().zip(sets) {
            let row = [wire::change::Step::Text(part)];
            let (ty, value) = if set { (Type::Update, Some(&v[..])) } else { (Type::Remove, None) };
            wire::ask::put_ask_write(&mut m, ty, &row, &[], None, value, wire::ask::Guard::None);
        }
        frame::end_message(&mut m, at, 0).expect("an ASK ends");
        let body = &m[ix(frame::MESSAGE_HEAD)..];
        data(&wire::ask::ask(m[1], body, &mut wire::Keys::default()).expect("the ask reads"))
    }

    #[test]
    fn a_write_is_data_when_any_change_is_not_a_remove() {
        assert!(data_of(&[true]) && data_of(&[false, true]) && data_of(&[true, false, false]));
        assert!(!data_of(&[false]) && !data_of(&[false, false]));
    }

    #[test]
    fn each_span_is_drawn_in_its_windows_and_only_short_has_any() {
        let mut free = [0u32; 3];
        for seed in 1..=200 {
            let d = Disks::plan(&FullConfig::SHORT, seed);
            for server in 0..3 {
                let spans = d.spans(server);
                assert!(spans.len() <= 2, "seed {seed}: {spans:?}");
                for s in spans {
                    assert!((20..380).contains(&s.from) && (s.from + 20..s.from + 220).contains(&s.to), "{s:?}");
                    assert!(s.free == 0 || (RESERVE..RESERVE + (4 << 20)).contains(&s.free), "{s:?}");
                    free[usize::from(s.free > 0)] += 1;
                    assert_eq!(
                        d.free(server, s.from),
                        d.spans(server).iter().find(|t| t.from <= s.from && s.from < t.to).map_or(0, |t| t.free)
                    );
                }
                assert!(spans.iter().all(|s| s.to > 0) && d.free(server, 0) == ROOMY && d.free(server, 1_000) == ROOMY);
            }
            for cfg in FullConfig::ALL.iter().filter(|c| c.name != "short") {
                assert!((0..cfg.servers).all(|k| Disks::plan(cfg, seed).spans(k).is_empty()), "{} has spans", cfg.name);
            }
        }
        // Both forms of a span are drawn.
        assert!(free[0] > 0 && free[1] > 0, "{free:?}");
    }

    /// A forged run of `cfg`: server 0, whose disk has one span from tick
    /// 50 to 80 on `short`, sends a refusal `disk-full` it judged at tick
    /// `now`.
    fn judged(cfg: FullConfig, now: u32) {
        let mut w = FullWorld::new(cfg);
        if cfg.changes == Changes::Short {
            w.machines.disks.spans = alloc::vec![alloc::vec![Span { from: 50, to: 80, free: 0 }]; 3];
        }
        (w.now, w.monitor.disk_full) = (now, 1);
        w.disk_full(0);
        assert_eq!(w.monitor.disk_full, 0, "each step's count is read once");
    }

    /// `disk-full` (2) and (3): a refusal 100 ms past its disk's span fails
    /// the seed.
    #[test]
    #[should_panic(
        expected = "monitor: disk-full: server 0 refused a write disk-full at tick 180, its disk out of every span"
    )]
    fn disk_full_fails_a_refusal_100_ms_past_its_disk_s_span() {
        judged(FullConfig::SHORT, 180);
    }

    /// The same run put right: the refusal in the span, or less than 100
    /// ms past it.
    #[test]
    fn disk_full_takes_a_refusal_in_its_disk_s_span_or_just_past_it() {
        judged(FullConfig::SHORT, 50);
        judged(FullConfig::SHORT, 179);
    }

    /// A configuration with no span refuses no write `disk-full`.
    #[test]
    #[should_panic(expected = "monitor: disk-full: server 0 refused a write disk-full at tick 60")]
    fn disk_full_fails_any_refusal_where_no_disk_runs_short() {
        judged(FullConfig::CHURN, 60);
    }

    #[test]
    fn a_disk_is_lately_short_until_100_ms_past_its_span() {
        let d = Disks { spans: alloc::vec![alloc::vec![Span { from: 50, to: 80, free: 0 }]], ..Disks::default() };
        assert!(!d.lately(0, 49) && d.lately(0, 50) && d.lately(0, 179) && !d.lately(0, 180));
        assert!(d.free(0, 79) == 0 && d.free(0, 80) == ROOMY && !d.lately(1, 60));
    }
}
