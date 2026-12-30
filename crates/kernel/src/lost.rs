//! A table lost (spec/DISK.md 2.6): another server took its folder, or the
//! folder went. `io`'s look finds it and hands form 15 to each thread that
//! holds the table, before the durable mark of the flush the look followed.
//!
//! The copies here close, so nothing that waited for their rows is ever
//! said. The table stays open to the main thread, its rows as they stand,
//! with no leader: a write judged and not answered is `unknown`, and an ask
//! is told `moved`, to the server that holds the table now.
//!
//! The table is taken again only by its name opened again. That asks the
//! store thread, as a first open does, which answers once `io` holds the
//! table; then the copies come back from its log, the entries the groups
//! here had applied passed over (`consensus/replay.rs`).

use alloc::string::String;

use crate::found::Dir;
use crate::node::{Fact, Node, NodeOut, IN};
use crate::opens::{Founds, StoreAsk, KEEP, WRITE};

/// A table lost, until a copy of it speaks again.
#[derive(Debug, Default)]
pub(crate) struct Lost {
    /// The live server that holds it, `""` when none is known.
    pub(crate) holder: String,
    stage: Stage,
}

/// Where a lost table stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Stage {
    /// No open asks for it.
    #[default]
    Gone,
    /// Its name was opened again, and the open waits for its folder.
    Asked,
    /// `io` holds it again; its restore is asked.
    Held,
}

impl Node {
    /// Form 15: the live server at `address` holds the table numbered
    /// `number`, `""` when none does. An open that waits for the table says
    /// so (spec/DISK.md 2.10); a table open here is lost.
    pub(crate) fn holder(&mut self, number: u64, address: &str, out: &mut NodeOut) {
        let Some(r) = self.resources.get_mut(&number) else {
            return self.opens.held_by(number, address);
        };
        let lost = r.lost.get_or_insert_default();
        lost.holder = String::from(address);
        if lost.stage == Stage::Asked {
            return;
        }
        lost.stage = Stage::Gone;
        let id = r.id;
        let led = r.groups.each_ref().map(|h| h.as_ref().map(|h| h.term.is_some()));
        self.drive.as_mut().expect(IN).close(id);
        self.unkept(number);
        for (group, led) in (0u16..).zip(led) {
            let Some(led) = led else { continue };
            if led {
                self.fact(None, &id, group, &Fact::Lost, out);
            }
            self.fact(None, &id, group, &Fact::Leader { leader: None }, out);
        }
    }

    /// The name of the table numbered `number`, open here, is opened again:
    /// one lost asks the store thread for its folder, once.
    pub(crate) fn open_again(&mut self, number: u64, out: &mut NodeOut) {
        let r = self.resources.get_mut(&number).expect(IN);
        if let Some(lost) = r.lost.as_mut().filter(|l| l.stage == Stage::Gone) {
            lost.stage = Stage::Asked;
            out.stores.push(StoreAsk { resource: number, form: WRITE, name: r.name.clone(), id: r.id });
        }
    }

    /// The store's answer of `form` to [`Node::open_again`]'s ask: `io`
    /// holds the table, whose id is `id`. A folder that is another table's
    /// by now stays lost.
    pub(crate) fn taken_again(&mut self, number: u64, form: u8, id: [u8; 16]) {
        let Some(r) = self.resources.get_mut(&number) else { return };
        let Some(lost) = r.lost.as_mut().filter(|l| l.stage == Stage::Asked && r.id == id) else { return };
        lost.stage = Stage::Held;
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
        // An open founded here may wait for the id kept and nothing else.
        self.touch(number);
    }
}
