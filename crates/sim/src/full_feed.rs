//! The log a kernel thread's Node feeds on, in the full-stack world: the
//! stand-in for `io`'s kernel thread's reads of the log (`ask_logs` and `fed`
//! in its `kthread.rs`, `JournalReader::log` in its `reader.rs`), as spec/LOG.md pick 5
//! sets them. A feed is asked a piece of the log only while `flow` takes
//! its log (`Links::takes_log`): a top part down from its end, or the
//! entries up from an index, each piece at most `PAST_CAP` bytes of
//! batches and at least one entry, kind 21's form 1 (`LogFrom`) first,
//! then form 2 (`Past`) an entry at a time. A new ask of the feed is a
//! fresh piece, and nothing is fed for a feed Node dropped. The world's
//! cut of a group's log holds no entry below the cut's.

use crate::full::{FullWorld, In};
use crate::num::{ix, len64};
use alloc::boxed::Box;
use alloc::vec::Vec;
use kernel::flow::{Ask, LinkId};
use kernel::Feed;

/// A piece of a feed's log as `io` reads one (its `JournalReader::log`):
/// asked while `flow` takes the feed's log, fed while Node's feed takes the
/// next index of it (spec/LOG.md pick 5).
#[derive(Clone, Debug)]
pub(crate) struct LogPiece {
    /// Node's feed at the ask.
    pub(crate) feed: Feed,
    /// The next index it gives, and the index it ends before.
    pub(crate) next: u64,
    pub(crate) end: u64,
}

impl FullWorld {
    /// What a thread's log feeds give next, if anything, with the piece it
    /// leaves (server/DESIGN.md 2.11), as `io`'s kernel thread feeds them
    /// (`ask_logs`, `fed`): a piece in flight gives the next index Node's
    /// feed takes of it, while the feed asks as at the piece's ask, and
    /// passes over those the feed is past; else a feed owed a `LogFrom`, or
    /// below its end, and whose log `flow` takes (`Links::takes_log`), is
    /// asked a piece of its own.
    pub(crate) fn feed(&self, server: u32, thread: u32) -> Option<(In, (u32, u64), Option<LogPiece>)> {
        let s = &self.servers[ix(server)];
        let t = &s.threads[ix(thread)];
        let takes =
            |n: Option<u64>, p: &LogPiece, f: &Feed| n.filter(|&n| f.ask == p.feed.ask && n >= p.next && n < p.end);
        let mut wants = t.node.feeds().filter(|f| f.owed || f.next.is_some_and(|n| n < f.to));
        let f = wants.find(|f| {
            let fed = t.pieces.get(&(f.link, f.sub)).is_some_and(|p| takes(f.next, p, f).is_some());
            fed || t.node.flow().takes_log(LinkId { no: f.link, local: f.link == 0 }, f.sub)
        })?;
        let key = (f.link, f.sub);
        let id = *s.numbers.get(&f.resource).expect("a feed of a resource open");
        let size = |i: u64| {
            let (_, batch, _) = self
                .held(server, id, f.group, i)
                .unwrap_or_else(|| panic!("monitor: world: the log lacks entry {i} below a feed"));
            len64(batch)
        };
        let past = |n: u64, p: LogPiece| {
            let (_, batch, chain) = self.held(server, id, f.group, n).expect("a piece's entry is held");
            let chain = if batch.is_empty() { 0 } else { chain };
            let (link, sub) = key;
            (In::Past { link, sub, index: n, batch: batch.to_vec(), chain }, key, Some(LogPiece { next: n + 1, ..p }))
        };
        if let Some(p) = t.pieces.get(&key) {
            if let Some(n) = takes(f.next, p, f) {
                return Some(past(n, p.clone()));
            }
        }
        // The world's cut of the group's log, if any: it holds no entry
        // below the cut's.
        let cut = self.cuts.get(&(id, f.group));
        let lo = cut.map_or(1, |c| c.index + 1);
        let first = match (f.owed, f.ask) {
            (true, Ask::Top) => 1,
            (true, Ask::From(from)) => from.max(1),
            (false, _) => f.next.unwrap_or(1).max(1),
        };
        // At most `PAST_CAP` bytes of batches and at least one entry: a top
        // part down from `to`, else up from its first.
        let top = (f.owed, f.ask) == (true, Ask::Top);
        let start = if first >= f.to {
            f.to
        } else if f.owed {
            first.max(lo)
        } else {
            first
        };
        let mut piece = LogPiece { feed: *f, next: start, end: f.to };
        let span: Box<dyn Iterator<Item = u64>> =
            if top { Box::new((start..f.to).rev()) } else { Box::new(start..f.to) };
        let mut bytes = 0;
        for (k, i) in span.enumerate() {
            bytes += size(i);
            if k > 0 && bytes > kernel::flow::PAST_CAP {
                (piece.next, piece.end) = if top { (i + 1, f.to) } else { (start, i) };
                break;
            }
        }
        if !f.owed {
            return Some(past(piece.next, piece));
        }
        let at = cut.map_or(Vec::new(), |c| c.at.clone());
        let (link, sub, first) = (f.link, f.sub, piece.next);
        Some((In::LogFrom { link, sub, first, cut: at }, key, Some(piece)))
    }
}
