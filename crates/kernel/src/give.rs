//! A group handed over to another start of this root (spec/DISK.md 2.14):
//! no ask of it is cut off.
//!
//! The start that should hold it, whose `io` says so by form 28, asks by
//! `TRANSFER` on its link to the holder. The holder, its group's only voter,
//! takes no new call there, and once none runs no new write either: each is
//! told `retry`. Once every row it wrote is flushed, applied and answered, it
//! gives the group: its copy closes, as of a table lost (`lost.rs`), and `io`
//! lets the hold go. One that is not done within an election timeout keeps
//! the group.

use alloc::vec::Vec;

use rule::rule;
use wire::tape::Group;

use crate::node::{Node, NodeOut, IN};
use crate::opens::Founds;
use crate::resource::Held;

/// What this server gives: each group of a table that its Node holds, which
/// is one where the groups are apart. One table at a time, so none waits for
/// another's calls.
#[derive(Debug)]
pub(crate) struct Giving {
    /// The table's number.
    number: u64,
    /// When it gives up, in steady milliseconds.
    until: u64,
}

impl Node {
    /// Form 28: this server start should hold the table numbered `number`,
    /// which it follows: its holder is asked for it, if a link to it is up.
    pub(crate) fn wants(&mut self, number: u64, out: &mut NodeOut) {
        let Some(holder) = self.resources.get(&number).and_then(|_| self.followed_on(number)) else { return };
        let r = &self.resources[&number];
        let mut msg = Vec::new();
        for group in (0..2).filter(|&g| r.holds(g)) {
            self.drive.as_ref().expect(IN).ask_lead((r.id, group), &mut msg);
        }
        self.send(holder, &msg, out);
    }

    /// Another start of this root asks for group `g`. Of a table this server
    /// does not lead alone, or is still founding, and while it gives another,
    /// the ask is passed over: it comes again.
    pub(crate) fn asked_for(&mut self, g: Group) {
        let Some(&number) = self.ids.get(&g.resource) else { return };
        let (r, d) = (&self.resources[&number], self.drive.as_ref().expect(IN));
        let alone = |h: &Held| h.term.is_some() && d.lone((r.id, h.g.opts().group));
        if self.giving.is_none() && r.founds == Founds::No && r.groups.iter().flatten().all(alone) {
            self.giving = Some(Giving { number, until: self.now.saturating_add(self.election_ms) });
        }
    }

    /// Whether a new ask of a group of table `number`, a call or a write, waits
    /// for the group's next holder.
    pub(crate) fn gives(&self, number: u64, call: bool) -> bool {
        let gives = self.giving.as_ref().is_some_and(|g| g.number == number);
        gives && (call || self.resources[&number].groups.iter().flatten().all(|h| h.g.calls.ended()))
    }

    /// At a step's end: the groups given, once nothing of them is under way.
    /// Whether they were.
    pub(crate) fn give(&mut self, out: &mut NodeOut) -> bool {
        let Some(&Giving { number, until }) = self.giving.as_ref() else { return false };
        let r = self.resources.get(&number).filter(|r| r.groups.iter().flatten().all(|h| h.term.is_some()));
        let over = r.is_none();
        let done = r.is_some_and(|r| {
            let d = self.drive.as_ref().expect(IN);
            let under_way = |h: &Held| {
                let open = h.waits || h.dropped.is_some() || h.g.open.count > 0 || !h.g.calls.none();
                open || h.g.applied() != d.last((r.id, h.g.opts().group))
            };
            rule!("dir-lease.7/give", !r.groups.iter().flatten().any(under_way), off = true)
        });
        if done {
            self.given(number, out);
        }
        if done || over || self.now >= until {
            self.giving = None;
        }
        done
    }
}
