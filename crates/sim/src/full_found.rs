//! The world's store (spec/HEAL.md 2.3, "Wired in Node and `io`"): one
//! folder that every server's creates go to, as `objects` on one box, and
//! each machine's ids, which a crash keeps and a wipe loses (a wiped dir
//! comes back as another machine, which holds none).
//! An ask is done at once and answered as an input after the step that
//! asked, as a disk's are.
//!
//! The `one-id` monitor (5.1) holds here: every copy of a name, on every
//! server and in every life, opens with one id, until the table of that id
//! is dropped (spec/DROP.md 4): then the name has another. So does
//! `dropped-freed` (spec/DROP.md 7): a machine told to free a table, or
//! started after the table went, keeps nothing of it, writes no row of it
//! again, and at a seed's end no server holds one open.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec::Vec;

use kernel::found::{Dir, Held};
use kernel::opens::{StoreAsk, CREATE, FREE, KEEP, LEAVE, LOOK, MARK, WRITE};

use crate::exec::Out;
use crate::full::{FullWorld, In, Msg, Srv};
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
    /// The name of each table any server opened.
    named: BTreeMap<[u8; 16], String>,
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
            CREATE => return Some((CREATE, self.create(&a.name, a.id))),
            form => panic!("monitor: one-id: a store ask of form {form}"),
        }
        Some((a.form, a.id))
    }

    /// The id the store holds for `name` once it was asked to create it with
    /// `id`: the first, until its table is dropped.
    fn create(&mut self, name: &str, id: [u8; 16]) -> [u8; 16] {
        let kept = self.stored.entry(String::from(name)).or_insert(id);
        if self.gone.contains(kept) {
            *kept = id;
        }
        *kept
    }

    /// A root alone founds `name` with its candidate `id` and asks no store
    /// (spec/DISK.md 2.9): one id, however often its takers begin, until the
    /// table is dropped.
    pub(crate) fn founds(&mut self, name: &str, id: [u8; 16]) {
        let first = self.create(name, id);
        assert!(first == id, "monitor: one-id: a root founds {name} with id {id:02x?}, after {first:02x?}");
    }

    /// The root that held `name` is gone whole: its next id is another's.
    pub(crate) fn forget(&mut self, name: &str) {
        self.stored.remove(name);
        self.opened.remove(name);
    }

    /// Whether the table `id` is marked gone: what its copies still do, each
    /// until it closes, need not last.
    pub(crate) fn is_gone(&self, id: &[u8; 16]) -> bool {
        self.gone.contains(id)
    }

    /// Whether the table `id`, opened by any server, is one of `name`.
    pub(crate) fn is(&self, id: &[u8; 16], name: &str) -> bool {
        self.named.get(id).is_some_and(|n| n == name)
    }

    /// A table marked gone that `machine` still has a file of.
    fn left(&self, machine: u32) -> Option<[u8; 16]> {
        self.files.get(ix(machine))?.values().filter_map(|d| d.id()).find(|id| self.gone.contains(id))
    }

    /// `machine`'s id files at a boot, rising by name, each with what its
    /// journal holds of the id's home group.
    pub(crate) fn ids(&self, machine: u32, journal: &Journal) -> Vec<(String, Dir, Held)> {
        let files = self.files.get(ix(machine)).into_iter().flatten();
        let held = files.map(|(name, &dir)| {
            let (Dir::Candidate(id) | Dir::Id(id)) = dir else { unreachable!("an id file holds an id") };
            (name.clone(), dir, journal.home(id))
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
        self.objects.stored.get(name).copied().unwrap_or_default()
    }

    /// `one-id` at `server`'s open of `name` with `id`; the monitor
    /// learns `#sessions`' id from it.
    pub(crate) fn opened(&mut self, server: u32, name: &str, id: [u8; 16]) {
        self.objects.named.insert(id, String::from(name));
        // What a life still up opens of a root gone whole went with it.
        if self.root.gone(server) {
            return;
        }
        self.objects.opened(server, name, id);
        if name == "#sessions" {
            self.monitor.sessions_opened(id);
        }
    }

    /// The calls of thread `thread`'s groups that the drop of their table
    /// ended since its last gather: each was an item at a wake, which that
    /// gather finds no more (spec/DROP.md 2).
    pub(crate) fn unheard(&mut self, server: u32, thread: u32) -> u64 {
        let Srv { threads, numbers, .. } = &mut self.servers[ix(server)];
        let t = &mut threads[ix(thread)];
        let mut new = 0;
        for at in numbers.keys().flat_map(|&n| [(n, 0), (n, 1)]) {
            if let Some((g, _)) = t.node.group(at.0, at.1) {
                let count = g.tally().unheard;
                new += count - core::mem::replace(t.unheard.entry(at).or_default(), count);
            }
        }
        new
    }

    /// A start of `server` frees each table that went while it was down, as
    /// `io`'s does before it reads the journal (spec/DROP.md 4).
    pub(crate) fn free_gone(&mut self, server: u32) {
        while let Some(id) = self.objects.left(server) {
            self.objects.files[ix(server)].retain(|_, dir| dir.id() != Some(id));
            self.store[ix(server)].free(id);
        }
    }

    /// `dropped-freed`, at a seed's end: what `server` still holds of a
    /// table that went, in words.
    pub(crate) fn holds_gone(&self, server: u32) -> Option<String> {
        let (o, k) = (&self.objects, ix(server));
        let open = self.servers[k].numbers.values().find(|id| o.gone.contains(*id));
        let log = self.store[k].written.keys().chain(self.store[k].flushed.keys()).map(|g| &g.0);
        let log = log.into_iter().find(|id| o.gone.contains(*id));
        let (id, what) = match (open, o.left(server), log) {
            (Some(id), _, _) => (*id, "open"),
            (_, Some(id), _) => (id, "in its id file"),
            (_, _, Some(id)) => (*id, "in its log"),
            _ => return None,
        };
        Some(alloc::format!("server {server} holds the dropped table {:02x?} {what}", &id[..2]))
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
            let answer = self.objects.ask(server, &a);
            match a.form {
                // What any copy applied of it need not outlive a crash now.
                MARK => self.applied.retain(|((g, _), _), _| *g != a.id),
                FREE => self.store[ix(server)].free(a.id),
                _ => {}
            }
            let Some((form, id)) = answer else { continue };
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
