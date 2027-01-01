//! The world's store (spec/HEAL.md 2.3, "Wired in Node and `io`"): one
//! folder that every server's creates go to, as `objects` on one box, and
//! each machine's ids, which a crash keeps and a wipe loses (a wiped dir
//! comes back as another machine, which holds none).
//! An ask is done at once and answered as an input after the step that
//! asked, as a disk's are.
//!
//! The `one-id` monitor (5.1) holds here: every copy of a name, on every
//! server and in every life, opens with one id, until the table of that id
//! is dropped (spec/DROP.md 4): then the name has another.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec::Vec;

use kernel::found::{Dir, Held};
use kernel::opens::{StoreAsk, CREATE, FREE, KEEP, LEAVE, LOOK, MARK, WRITE};

use crate::exec::Out;
use crate::full::{FullWorld, In, Msg};
use crate::full_journal::Journal;
use crate::num::ix;

/// The store and the id files.
#[derive(Debug, Default)]
pub(crate) struct Objects {
    /// The store's folder: each name's id, created once.
    stored: BTreeMap<String, [u8; 16]>,
    /// Each machine's id files, by name.
    files: Vec<BTreeMap<String, Dir>>,
    /// `one-id`: the id each name opened with first, on any server.
    opened: BTreeMap<String, [u8; 16]>,
    /// The ids marked gone.
    gone: BTreeSet<[u8; 16]>,
}

impl Objects {
    /// Empty, for a seed of `machines`.
    pub(crate) fn reset(&mut self, machines: u32) {
        *self = Objects { files: (0..machines).map(|_| BTreeMap::new()).collect(), ..Objects::default() };
    }

    /// One ask of `machine`'s Node, done whole: the form and the id its answer
    /// names, for one that is answered.
    pub(crate) fn ask(&mut self, machine: u32, a: &StoreAsk) -> Option<(u8, [u8; 16])> {
        let files = &mut self.files[ix(machine)];
        let gone = self.gone.contains(&a.id);
        match a.form {
            LEAVE => return None,
            FREE => {
                files.retain(|_, dir| dir.id() != Some(a.id));
                return None;
            }
            MARK => _ = self.gone.insert(a.id),
            LOOK if !gone => return Some((LOOK, [0; 16])),
            WRITE | CREATE | KEEP if gone => return Some((LOOK, a.id)),
            LOOK => {}
            WRITE => _ = files.insert(a.name.clone(), Dir::Candidate(a.id)),
            KEEP => _ = files.insert(a.name.clone(), Dir::Id(a.id)),
            CREATE => {
                let id = self.stored.entry(a.name.clone()).or_insert(a.id);
                if self.gone.contains(id) {
                    *id = a.id;
                }
                return Some((CREATE, *id));
            }
            form => panic!("monitor: one-id: a store ask of form {form}"),
        }
        Some((a.form, a.id))
    }

    /// The id the store holds for `name`, once one is created.
    pub(crate) fn stored(&self, name: &str) -> Option<[u8; 16]> {
        self.stored.get(name).copied()
    }

    /// `machine`'s id files at a boot, rising by name, each with what its
    /// journal holds of the id's home group; a table dropped is none.
    pub(crate) fn ids(&self, machine: u32, journal: &Journal) -> Vec<(String, Dir, Held)> {
        let files = self.files.get(ix(machine)).into_iter().flatten();
        let held = files.filter_map(|(name, &dir)| {
            let (Dir::Candidate(id) | Dir::Id(id)) = dir else { unreachable!("an id file holds an id") };
            (!self.gone.contains(&id)).then(|| (name.clone(), dir, journal.home(id)))
        });
        held.collect()
    }

    /// `one-id`: `server` opened `name` with `id`, which must be the id
    /// every other copy of the name opened with, or another once that one's
    /// table is dropped.
    pub(crate) fn opened(&mut self, server: u32, name: &str, id: [u8; 16]) {
        if self.opened.get(name).is_some_and(|first| *first != id && self.gone.contains(first)) {
            self.opened.remove(name);
        }
        let first = *self.opened.entry(String::from(name)).or_insert(id);
        assert!(
            first == id,
            "monitor: one-id: server {server} opened {name} with id {id:02x?}, another copy with {first:02x?}"
        );
    }
}

impl FullWorld {
    /// The id the store holds for `name`, which every copy of it opens
    /// with (`one-id`); all zeros, which no copy holds, before one is
    /// created.
    #[must_use]
    pub fn id(&self, name: &str) -> [u8; 16] {
        self.objects.stored(name).unwrap_or_default()
    }

    /// `one-id` at `server`'s open of `name` with `id`; the monitor
    /// learns `#sessions`' id from it.
    pub(crate) fn opened(&mut self, server: u32, name: &str, id: [u8; 16]) {
        self.objects.opened(server, name, id);
        if name == "#sessions" {
            self.monitor.sessions_opened(id);
        }
    }

    /// The id files a life of `server` boots with.
    pub(crate) fn boot_ids(&self, server: u32) -> Vec<(String, Dir, Held)> {
        if self.root.on {
            return self.root_ids(server);
        }
        self.objects.ids(server, self.journal(server))
    }

    /// A step's store asks: each done, its answer into the asking thread's
    /// queue, after the step.
    pub(crate) fn store_out(&mut self, server: u32, thread: u32, asks: &mut Vec<StoreAsk>, out: &mut Out<'_, Msg>) {
        if self.root.on {
            return self.root_asks(server, thread, asks, out);
        }
        for a in asks.drain(..) {
            let Some((form, id)) = self.objects.ask(server, &a) else { continue };
            let t = &mut self.servers[ix(server)].threads[ix(thread)];
            t.queue.push_back(In::Store { resource: a.resource, form, id });
        }
    }
}

/// Id files as Node takes them (`NodeOpts.ids`).
pub(crate) fn known(ids: &[(String, Dir, Held)]) -> Vec<kernel::Known<'_>> {
    ids.iter().map(|(name, dir, home)| kernel::Known { name, dir: *dir, home: *home }).collect()
}

/// A life's id files as text, SHAPES 6.1's `ids` field
/// (`wire::ids::put_ids`). A trace keeps it beside each life's tapes
/// (spec/RECORDER.md 5.1), so a replay makes the life's front with them.
#[must_use]
pub fn ids_text(ids: &[(String, Dir, Held)]) -> String {
    let mut t = String::new();
    wire::ids::put_ids(&mut t, ids.iter().map(|(name, dir, home)| (name.as_str(), *dir, *home)));
    t
}

/// [`ids_text`] read back.
///
/// # Errors
/// What does not read, in words.
pub fn read_ids(text: &str) -> Result<Vec<(String, Dir, Held)>, String> {
    wire::ids::read_ids(text).ok_or_else(|| alloc::format!("the ids `{text}` do not read"))
}
