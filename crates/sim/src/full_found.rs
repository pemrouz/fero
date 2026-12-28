//! The world's store (spec/HEAL.md 2.3, "Wired in Node and `io`"): one
//! folder that every server's creates go to, as `objects` on one box, and
//! each machine's resource id files, which a crash keeps and a wipe loses
//! (a wiped dir comes back as another machine, whose files start empty).
//! An ask is done at once and answered as an input after the step that
//! asked, as a disk's are.
//!
//! The `one-id` monitor (5.1) holds here: every copy of a name, on every
//! server and in every life, opens with one id.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use kernel::found::{Dir, Held};
use kernel::opens::{StoreAsk, CREATE, KEEP, WRITE};

use crate::full::{FullWorld, In};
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
}

impl Objects {
    /// Empty, for a seed of `machines`.
    pub(crate) fn reset(&mut self, machines: u32) {
        self.stored.clear();
        self.files.clear();
        self.files.resize_with(ix(machines), BTreeMap::new);
        self.opened.clear();
    }

    /// One ask of `machine`'s Node, done whole: the id its answer names.
    fn ask(&mut self, machine: u32, a: &StoreAsk) -> [u8; 16] {
        let files = &mut self.files[ix(machine)];
        match a.form {
            WRITE => {
                files.insert(a.name.clone(), Dir::Candidate(a.id));
                a.id
            }
            CREATE => *self.stored.entry(a.name.clone()).or_insert(a.id),
            KEEP => {
                files.insert(a.name.clone(), Dir::Id(a.id));
                a.id
            }
            form => panic!("monitor: one-id: a store ask of form {form}"),
        }
    }

    /// The id the store holds for `name`, once one is created.
    pub(crate) fn stored(&self, name: &str) -> Option<[u8; 16]> {
        self.stored.get(name).copied()
    }

    /// `machine`'s id files at a boot, rising by name, each with what its
    /// journal holds of the id's home group.
    pub(crate) fn ids(&self, machine: u32, journal: &Journal) -> Vec<(String, Dir, Held)> {
        let files = self.files.get(ix(machine)).into_iter().flatten();
        files
            .map(|(name, &dir)| {
                let (Dir::Candidate(id) | Dir::Id(id)) = dir else { unreachable!("an id file holds an id") };
                (name.clone(), dir, journal.home(id))
            })
            .collect()
    }

    /// `one-id`: `server` opened `name` with `id`, which must be the id
    /// every other copy of the name opened with.
    pub(crate) fn opened(&mut self, server: u32, name: &str, id: [u8; 16]) {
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

    /// A step's store asks: each done, its answer into the asking thread's
    /// queue, after the step.
    pub(crate) fn store_out(&mut self, server: u32, thread: u32, asks: &mut Vec<StoreAsk>) {
        for a in asks.drain(..) {
            let id = self.objects.ask(server, &a);
            let t = &mut self.servers[ix(server)].threads[ix(thread)];
            t.queue.push_back(In::Store { resource: a.resource, form: a.form, id });
        }
    }
}

/// Id files as Node takes them (`NodeOpts.ids`).
pub(crate) fn known(ids: &[(String, Dir, Held)]) -> Vec<kernel::Known<'_>> {
    ids.iter().map(|(name, dir, home)| kernel::Known { name, dir: *dir, home: *home }).collect()
}

/// A life's id files as text, as SHAPES 6.1's `ids` field writes them:
/// `-` for none, else each `<name in hex>:<state>:<id in 32 hex
/// digits>:<home>`, a comma between. A trace keeps it beside each life's
/// tapes (spec/RECORDER.md 5.1), so a replay makes the life's front with
/// them.
#[must_use]
pub fn ids_text(ids: &[(String, Dir, Held)]) -> String {
    use core::fmt::Write;
    let mut t = String::new();
    for (name, dir, home) in ids {
        let (state, id) = match dir {
            Dir::Candidate(id) => (1, id),
            Dir::Id(id) => (2, id),
            Dir::Nothing => unreachable!("an id file holds an id"),
        };
        if !t.is_empty() {
            t.push(',');
        }
        for b in name.bytes() {
            let _ = write!(t, "{b:02x}");
        }
        let _ = write!(t, ":{state}:");
        for b in id {
            let _ = write!(t, "{b:02x}");
        }
        let _ = write!(t, ":{}", home_digit(*home));
    }
    if t.is_empty() {
        t.push('-');
    }
    t
}

/// SHAPES 6.1's `<home>`: 0 nothing, 1 a copy, 2 the first entry.
const fn home_digit(home: Held) -> u8 {
    match home {
        Held::Nothing => 0,
        Held::Copy => 1,
        Held::First => 2,
    }
}

/// [`ids_text`] read back.
///
/// # Errors
/// What does not read, in words.
pub fn read_ids(text: &str) -> Result<Vec<(String, Dir, Held)>, String> {
    let bad = || alloc::format!("the ids `{text}` do not read");
    let unhex = |h: &str| -> Option<Vec<u8>> {
        h.len().is_multiple_of(2).then_some(())?;
        (0..h.len()).step_by(2).map(|i| u8::from_str_radix(h.get(i..i + 2)?, 16).ok()).collect()
    };
    if text == "-" {
        return Ok(Vec::new());
    }
    let mut ids = Vec::new();
    for one in text.split(',') {
        let mut part = one.split(':');
        let mut next = || part.next().ok_or_else(bad);
        let name = String::from_utf8(unhex(next()?).ok_or_else(bad)?).map_err(|_| bad())?;
        let state = next()?;
        let id: [u8; 16] = unhex(next()?).and_then(|b| b.try_into().ok()).ok_or_else(bad)?;
        let dir = match state {
            "1" => Dir::Candidate(id),
            "2" => Dir::Id(id),
            _ => return Err(bad()),
        };
        let home = match next()? {
            "0" => Held::Nothing,
            "1" => Held::Copy,
            "2" => Held::First,
            _ => return Err(bad()),
        };
        if part.next().is_some() || ids.last().is_some_and(|l: &(String, Dir, Held)| l.0 >= name) {
            return Err(bad());
        }
        ids.push((name, dir, home));
    }
    Ok(ids)
}
