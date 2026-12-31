//! A table lost (spec/DISK.md 2.6): another server took its folder, or the
//! folder went. `io`'s look finds it and hands form 15 to each thread that
//! holds the table, before the durable mark of the flush the look followed.
//!
//! The copies here close, so nothing that waited for their rows is ever
//! said. The table stays open to the main thread, its rows as they stand,
//! with no leader: a write judged and not answered is `unknown`, and an ask
//! is told `moved`, to the server that holds the table now, as each
//! subscription a client's link has of it is.
//!
//! The open the app was given still stands, so the step that loses the
//! table asks the store thread for it again, as a first open does. `io`
//! gives that ask once this thread's rows are flushed, and it is answered
//! once `io` holds the table; then the copies come back from its log, the
//! entries the groups here had applied passed over (`consensus/replay.rs`).

use alloc::string::String;
use alloc::vec::Vec;
use core::mem;

use crate::found::Dir;
use crate::lead::UNKNOWN;
use crate::node::{Fact, Node, NodeOut, IN};
use crate::opens::{Founds, StoreAsk, KEEP, WRITE};
use crate::resource::made;

/// A table lost, until a copy of it speaks again.
#[derive(Debug)]
pub(crate) struct Lost {
    /// The live server that holds it, `""` when none is known.
    pub(crate) holder: String,
    /// Whether `io` holds it again, its restore asked: else the store
    /// thread's answer is waited for.
    held: bool,
    /// The wall time of the loss.
    wall: u64,
}

impl Lost {
    /// The live server that holds it while this one waits for it.
    pub(crate) fn holder(&self) -> Option<&str> {
        (!self.held).then_some(&self.holder)
    }
}

impl Node {
    /// Form 15: the live server at `address` holds the table numbered
    /// `number`, `""` when none does. An open that waits for the table says
    /// so (spec/DISK.md 2.10); a table open here is lost, and asked for
    /// again at once. From then on the form says what the ask waits for:
    /// the holder, or, with `""`, nothing more, since the table is broken
    /// (2.3). The home group's Node says so each time, the loss too
    /// (kind 15), so the main thread ends the table's root calls' runs.
    pub(crate) fn holder(&mut self, number: u64, address: &str, out: &mut NodeOut) {
        let Some(r) = self.resources.get_mut(&number) else {
            return self.opens.held_by(number, address);
        };
        let waits = r.lost.as_ref().filter(|l| !l.held).map(|l| l.wall);
        let wall = waits.unwrap_or(self.wall);
        r.lost = Some(Lost { holder: String::from(address), held: false, wall });
        if r.holds(0) {
            self.opens.said.push((number, wall));
        }
        self.subs_moved(number, address, out);
        if waits.is_some() {
            return;
        }
        let r = &self.resources[&number];
        let id = r.id;
        let led = r.groups.each_ref().map(|h| h.as_ref().map(|h| h.term.is_some()));
        out.stores.push(StoreAsk { resource: number, form: WRITE, name: r.name.clone(), id });
        self.drive.as_mut().expect(IN).close(id);
        self.unkept(number);
        let r = self.resources.get_mut(&number).expect(IN);
        for (group, h) in (0u16..).zip(&mut r.groups) {
            let Some(h) = h else { continue };
            h.save = None;
            // One half loaded holds the save's index with part of its rows:
            // it is made again, to begin at a save or at the whole log, with
            // what the open gave it.
            if h.load.is_some() {
                let rows = h.g.keeps_rows();
                mem::replace(h, made(id, group, &self.index_key)).g.leave(&mut r.chunks);
                h.g.keep_rows(rows);
            }
        }
        self.sessions_opened(number);
        self.set_level(number);
        for (group, led) in (0u16..).zip(led) {
            let Some(led) = led else { continue };
            if led {
                self.fact(None, &id, group, &Fact::Lost, out);
            }
            self.fact(None, &id, group, &Fact::Leader { leader: None }, out);
        }
        self.roots_unknown(number, out);
    }

    /// Each root call of the table `number`, which this server says it
    /// waits for (kind 15), is answered `unknown`: no loss of a group ends
    /// one, and its run's own asks could wait here for good. The main
    /// thread ends the run. A call not handed up yet goes up no more; the
    /// end of one that was may be on its way, and is dropped.
    pub(crate) fn roots_unknown(&mut self, number: u64, out: &mut NodeOut) {
        let gone: Vec<_> = self.roots.iter().filter(|(_, &(n, _))| n == number).map(|(&at, &(_, o))| (at, o)).collect();
        self.roots.retain(|_, &mut (n, _)| n != number);
        self.opens.root_ended |= !gone.is_empty();
        for ((link, ask), owed) in gone {
            self.going.retain(|g| (g.1, g.2) != (link, ask));
            self.answer_code(link, ask, UNKNOWN, owed.then_some(number), out);
        }
    }

    /// The open resource whose id is `id`, but one lost that waits for its
    /// folder: a restore of it that finds the folder not held says it is
    /// lost. A view.
    #[must_use]
    pub fn held(&self, id: &[u8; 16]) -> Option<u64> {
        self.ids.get(id).copied().filter(|n| self.resources[n].lost.as_ref().is_none_or(|l| l.held))
    }

    /// The store's answer of `form` to [`Node::holder`]'s ask: `io`
    /// holds the table, whose id is `id`. A folder that is another table's
    /// by now stays lost. The answer to a founder's keep, made before the
    /// loss and read after it, cannot be told from it, and need not be: the
    /// restore it asks too early finds the table not held, and `io` says it
    /// is lost, so it is asked for once more.
    pub(crate) fn taken_again(&mut self, number: u64, form: u8, id: [u8; 16]) {
        let Some(r) = self.resources.get_mut(&number) else { return };
        let Some(lost) = r.lost.as_mut().filter(|l| !l.held && r.id == id) else { return };
        lost.held = true;
        // Another server may have founded it meanwhile.
        if form == KEEP {
            r.founds = Founds::No;
            self.opens.holds(&r.name, Dir::Id(id));
        }
        let founds = matches!(r.founds, Founds::First(_));
        // Both groups' under `one`, else the one this thread holds.
        let group = if r.holds(0) && r.holds(1) { None } else { Some(u16::from(r.holds(1))) };
        let applied = r.groups.each_ref().map(|h| h.as_ref().map_or(0, |h| h.g.applied()));
        self.drive.as_mut().expect(IN).open(id, group, (!founds, founds), applied);
        self.touch(number);
    }
}
