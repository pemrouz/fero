//! A log reader below what `flow` keeps in memory, fed from the journal
//! (spec/LOG.md pick 5): where the log starts, then an entry at a time, a
//! piece asked only while `flow` takes one.

use kernel::flow::{Ask, LinkId, PAST_CAP};
use kernel::{Feed, LogRead, NodeIn, Row};
use wire::num::len64;
use wire::tape::Group;

use crate::Solo;

/// A piece of a feed's log: the feed as it asked, the next index the piece
/// gives, and the one it ends before.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Piece {
    ask: Ask,
    next: u64,
    end: u64,
}

impl Solo {
    /// Feeds one reader one input, if one waits for its log; says whether.
    pub(crate) fn feed(&mut self) -> bool {
        let waits = |f: &&Feed| {
            let link = LinkId { no: f.link, local: f.link == 0 };
            (f.owed || f.next.is_some_and(|n| n < f.to))
                && (self.piece_at(f).is_some() || self.node.flow().takes_log(link, f.sub))
        };
        let Some(f) = self.node.feeds().find(waits).copied() else {
            self.pieces.clear();
            return false;
        };
        let group =
            Group { resource: self.node.id(f.resource).expect("solo: a feed's resource is open"), group: f.group };
        if let Some(p) = self.piece_at(&f) {
            self.past(&f, group, p);
            return true;
        }
        let p = self.piece(&f, group);
        if f.owed {
            self.pieces.insert((f.link, f.sub), p);
            let read = LogRead::From { first: p.next, cut: &[] };
            self.step(NodeIn::Log { link: f.link, sub: f.sub, read });
        } else {
            self.past(&f, group, p);
        }
        true
    }

    /// The piece in hand that still answers feed `f`, at the index it wants.
    fn piece_at(&self, f: &Feed) -> Option<Piece> {
        let p = self.pieces.get(&(f.link, f.sub))?;
        let next = f.next.filter(|n| f.ask == p.ask && (p.next..p.end).contains(n))?;
        Some(Piece { next, ..*p })
    }

    /// A fresh piece for `f`: the entries up from the index it asks, or the
    /// top part down from its end; at most [`PAST_CAP`] bytes and at least
    /// one entry.
    fn piece(&self, f: &Feed, group: Group) -> Piece {
        let size = |i: u64| self.journal.entry(group, i).and_then(Row::entry).map_or(0, |e| len64(e.2));
        let first = match f.ask {
            Ask::From(from) => f.next.unwrap_or(from).max(1),
            Ask::Top => f.next.unwrap_or(1).max(1),
        }
        .min(f.to);
        let top = f.owed && f.ask == Ask::Top;
        let (mut next, mut end, mut bytes) = if top { (f.to, f.to, 0) } else { (first, first, 0) };
        while next > first && top || end < f.to && !top {
            bytes += size(if top { next - 1 } else { end });
            if bytes > PAST_CAP && next < end {
                break;
            }
            if top {
                next -= 1;
            } else {
                end += 1;
            }
        }
        Piece { ask: f.ask, next, end }
    }

    /// The next entry of piece `p`, to feed `f`.
    fn past(&mut self, f: &Feed, group: Group, p: Piece) {
        let index = p.next;
        self.pieces.insert((f.link, f.sub), Piece { next: index + 1, ..p });
        let row = self.journal.entry(group, index).expect("solo: a fed entry is held");
        let batch = row.entry().map_or(&[][..], |e| e.2).to_vec();
        let chain = if batch.is_empty() { 0 } else { row.chain };
        self.step(NodeIn::Log { link: f.link, sub: f.sub, read: LogRead::Past { index, batch: &batch, chain } });
    }
}
