//! The table: projects, links, names and entries, each in a list of slots
//! whose freed slots are used again with the room their texts had, so a
//! table that holds about as much as it did makes no heap call.
//!
//! **Chains.** Each entry is on two chains, linked through the entries
//! themselves: its announcer's link's (`owned`), which a link's end walks
//! (`soft-directory.4`), and its name's, or for a machine its project's
//! machines', which a lookup and a withdrawal walk, in the order announced.
//! So each input walks only what it touches: a link's end its own entries,
//! a lookup and a withdrawal one name's entries, a lookup of machines its
//! project's machines.
//!
//! **The same entry.** A resource's entry is its project, its name and its
//! address; a machine's, its project and its peer id. A later announcement
//! of the same entry takes it over (`soft-directory.11`), so a server that
//! links again before its old link is seen closed keeps one entry, owned
//! by its new link.
//!
//! **Silence** (`soft-directory.4`). Each link keeps the beat it was last
//! heard on. A wheel of 32 lists holds, for each of the last beats, the
//! links heard on it, each link once a beat; at each beat the list of the
//! beat 20 before is read, and each link on it last heard then is ended.
//! A link's place on an older list is passed over once it is heard again.
//! So a beat reads only the links heard 20 beats before, whatever the
//! table's size.

use alloc::string::String;
use alloc::vec::Vec;

use rule::rule;
use wire::link_heal::Machine;
use wire::num::{ix, ix64, len32};

use crate::index::{Index, Keys, NONE};
use crate::{is, Counts, Effect, Effects, LinkNo, Named, View, Why, MAX_ENTRIES, SILENT_BEATS};

/// The wheel's lists, more than [`SILENT_BEATS`].
const WHEEL: u64 = 32;
const _: () = assert!(WHEEL > SILENT_BEATS);

/// The tag of a project's hash.
const PROJECT_TAG: u64 = u64::MAX;

/// A chain: its ends and its length.
#[derive(Clone, Copy, Debug)]
struct Chain {
    head: u32,
    tail: u32,
    /// The entries on it.
    len: u32,
}

const NO_CHAIN: Chain = Chain { head: NONE, tail: NONE, len: 0 };

impl Default for Chain {
    fn default() -> Chain {
        NO_CHAIN
    }
}

#[derive(Debug, Default)]
struct Project {
    live: bool,
    text: String,
    hash: u64,
    /// Links, names and machines that name it.
    uses: u64,
    /// Its machines, in the order announced.
    machines: Chain,
}

#[derive(Debug)]
struct LinkSlot {
    live: bool,
    no: LinkNo,
    project: u32,
    /// The beat it was last heard on.
    heard: u64,
    /// The beat whose wheel list it was last put on.
    listed: u64,
    /// The entries it announced and still owns.
    owned: Chain,
    /// Its machine, if it announced one.
    machine: u32,
}

impl Default for LinkSlot {
    /// A slot never used: on no beat's list.
    fn default() -> LinkSlot {
        LinkSlot {
            live: false,
            no: 0,
            project: NONE,
            heard: 0,
            listed: u64::MAX,
            owned: Chain::default(),
            machine: NONE,
        }
    }
}

#[derive(Debug, Default)]
struct Name {
    live: bool,
    project: u32,
    text: String,
    hash: u64,
    /// Its entries, in the order announced.
    entries: Chain,
}

#[derive(Debug)]
struct Entry {
    live: bool,
    /// A machine, or a resource held.
    machine: bool,
    project: u32,
    /// A resource's name.
    name: u32,
    /// Its announcer's link, or none (only with a rule switched off).
    owner: u32,
    own_prev: u32,
    own_next: u32,
    /// Its place on its name's chain, or its project's machines'.
    prev: u32,
    next: u32,
    address: String,
    /// A resource's id.
    id: [u8; 16],
    /// A machine's peer id, the copies it holds, its room and its code
    /// hashes, and its hash in the machines' index.
    peer: u64,
    copies: u64,
    room: u8,
    hashes: Vec<u8>,
    hash: u64,
}

impl Default for Entry {
    fn default() -> Entry {
        Entry {
            live: false,
            machine: false,
            project: NONE,
            name: NONE,
            owner: NONE,
            own_prev: NONE,
            own_next: NONE,
            prev: NONE,
            next: NONE,
            address: String::new(),
            id: [0; 16],
            peer: 0,
            copies: 0,
            room: 0,
            hashes: Vec::new(),
            hash: 0,
        }
    }
}

/// A slot of a list: a freed one, or one pushed at the end.
fn slot<T: Default>(list: &mut Vec<T>, free: &mut Vec<u32>) -> u32 {
    if let Some(s) = free.pop() {
        return s;
    }
    list.push(T::default());
    // A table of 2^32 slots of any kind cannot be held in memory.
    len32(list).map_or(NONE, |n| n - 1)
}

/// A buffer's room, in items.
fn room(capacity: impl TryInto<u64>) -> u64 {
    capacity.try_into().unwrap_or(u64::MAX)
}

/// The table.
#[derive(Debug)]
pub(crate) struct Table {
    keys: Keys,
    beat: u64,
    projects: Vec<Project>,
    free_projects: Vec<u32>,
    project_ix: Index,
    links: Vec<LinkSlot>,
    free_links: Vec<u32>,
    link_ix: Index,
    names: Vec<Name>,
    free_names: Vec<u32>,
    name_ix: Index,
    entries: Vec<Entry>,
    free_entries: Vec<u32>,
    machine_ix: Index,
    wheel: [Vec<u32>; 32],
    resources: u64,
    machines: u64,
    /// Announcements passed over for their link's cap.
    passed: u64,
}

impl Table {
    pub(crate) fn new(keys: Keys) -> Table {
        Table {
            keys,
            beat: 0,
            projects: Vec::new(),
            free_projects: Vec::new(),
            project_ix: Index::default(),
            links: Vec::new(),
            free_links: Vec::new(),
            link_ix: Index::default(),
            names: Vec::new(),
            free_names: Vec::new(),
            name_ix: Index::default(),
            entries: Vec::new(),
            free_entries: Vec::new(),
            machine_ix: Index::default(),
            wheel: Default::default(),
            resources: 0,
            machines: 0,
            passed: 0,
        }
    }

    // ---- links

    /// The slot of the link the host numbers `no`.
    pub(crate) fn link_of(&self, no: LinkNo) -> Option<u32> {
        let links = &self.links;
        self.link_ix.find(self.keys.number(u64::from(no)), |l| links[ix(l)].no == no)
    }

    /// A link up, of `project`.
    pub(crate) fn up(&mut self, no: LinkNo, project: &str) {
        if let Some(old) = self.link_of(no) {
            self.close(old);
        }
        let p = self.project(project);
        let l = slot(&mut self.links, &mut self.free_links);
        let link = &mut self.links[ix(l)];
        link.live = true;
        link.no = no;
        link.project = p;
        link.owned = NO_CHAIN;
        link.machine = NONE;
        // `listed` is kept: a slot used again in the beat it was put on
        // that beat's list is on it still, and goes on it once.
        self.link_ix.insert(self.keys.number(u64::from(no)), l);
        self.hear(l);
    }

    /// A sign of life on link `l`: any message.
    pub(crate) fn hear(&mut self, l: u32) {
        let beat = self.beat;
        let link = &mut self.links[ix(l)];
        link.heard = beat;
        if link.listed != beat {
            link.listed = beat;
            self.wheel[ix64(beat % WHEEL)].push(l);
        }
    }

    /// A link ends: every entry it made goes with it (`soft-directory.4`),
    /// and the table forgets it.
    pub(crate) fn close(&mut self, l: u32) {
        let drop = rule!("soft-directory.4", true, off = false);
        loop {
            let e = self.links[ix(l)].owned.head;
            if !is(e) {
                break;
            }
            if drop {
                self.remove(e);
            } else {
                self.own_cut(e);
            }
        }
        let link = &mut self.links[ix(l)];
        link.live = false;
        link.machine = NONE;
        let (no, p) = (link.no, link.project);
        self.link_ix.remove(self.keys.number(u64::from(no)), l);
        self.free_links.push(l);
        self.unuse(p);
    }

    /// Ends link `l` with the reason given.
    pub(crate) fn end(&mut self, l: u32, why: Why, fx: &mut Effects) {
        fx.list.push(Effect::End { link: self.links[ix(l)].no, why });
        self.close(l);
    }

    /// One beat: each link silent for [`SILENT_BEATS`] beats is ended.
    pub(crate) fn tick(&mut self, fx: &mut Effects) {
        self.beat += 1;
        let Some(due) = self.beat.checked_sub(SILENT_BEATS) else { return };
        let at = ix64(due % WHEEL);
        let list = core::mem::take(&mut self.wheel[at]);
        for &l in &list {
            let link = &self.links[ix(l)];
            if link.live && link.heard == due && rule!("soft-directory.4", true, off = false) {
                self.end(l, Why::Silent, fx);
            }
        }
        let mut list = list;
        list.clear();
        self.wheel[at] = list;
    }

    // ---- projects and names

    /// The project named `text`, made if new; one more use of it.
    fn project(&mut self, text: &str) -> u32 {
        let hash = self.keys.text(PROJECT_TAG, text.as_bytes());
        let projects = &self.projects;
        let p = match self.project_ix.find(hash, |p| projects[ix(p)].text == text) {
            Some(p) => p,
            None => {
                let p = slot(&mut self.projects, &mut self.free_projects);
                let project = &mut self.projects[ix(p)];
                project.live = true;
                project.text.clear();
                project.text.push_str(text);
                project.hash = hash;
                project.uses = 0;
                project.machines = NO_CHAIN;
                self.project_ix.insert(hash, p);
                p
            }
        };
        self.projects[ix(p)].uses += 1;
        p
    }

    /// One use of project `p` less; it goes with its last.
    fn unuse(&mut self, p: u32) {
        let project = &mut self.projects[ix(p)];
        project.uses -= 1;
        if project.uses == 0 {
            project.live = false;
            let hash = project.hash;
            self.project_ix.remove(hash, p);
            self.free_projects.push(p);
        }
    }

    /// The name `text` of project `p`, if the table holds it.
    fn name_of(&self, p: u32, text: &str) -> Option<u32> {
        let names = &self.names;
        let hash = self.keys.text(u64::from(p), text.as_bytes());
        self.name_ix.find(hash, |n| names[ix(n)].project == p && names[ix(n)].text == text)
    }

    /// The name `text` of project `p`, made if new.
    fn name(&mut self, p: u32, text: &str) -> u32 {
        let hash = self.keys.text(u64::from(p), text.as_bytes());
        let names = &self.names;
        if let Some(n) = self.name_ix.find(hash, |n| names[ix(n)].project == p && names[ix(n)].text == text) {
            return n;
        }
        let n = slot(&mut self.names, &mut self.free_names);
        let name = &mut self.names[ix(n)];
        name.live = true;
        name.project = p;
        name.text.clear();
        name.text.push_str(text);
        name.hash = hash;
        name.entries = NO_CHAIN;
        self.name_ix.insert(hash, n);
        self.projects[ix(p)].uses += 1;
        n
    }

    // ---- announcements and withdrawals

    /// Whether link `l` holds its cap, [`MAX_ENTRIES`], so an announcement
    /// that would add to its entries is passed over and counted, and the
    /// link stays (`soft-directory.4`, V5-83).
    fn full(&mut self, l: u32) -> bool {
        let full = rule!("soft-directory.4", self.links[ix(l)].owned.len >= MAX_ENTRIES, off = false);
        self.passed += u64::from(full);
        full
    }

    /// `ANNOUNCE` kind 1 on link `l`.
    pub(crate) fn announce(&mut self, l: u32, name: &str, id: [u8; 16], address: &str) {
        let p = self.links[ix(l)].project;
        let n = self.name(p, name);
        let mut e = self.names[ix(n)].entries.head;
        while is(e) && self.entries[ix(e)].address != address {
            e = self.entries[ix(e)].next;
        }
        if is(e) {
            if self.entries[ix(e)].owner == l || !self.full(l) {
                self.entries[ix(e)].id = id;
                self.claim(e, l);
            }
            return;
        }
        if self.full(l) {
            if !is(self.names[ix(n)].entries.head) {
                self.free_name(n);
            }
            return;
        }
        let e = slot(&mut self.entries, &mut self.free_entries);
        let entry = &mut self.entries[ix(e)];
        entry.live = true;
        entry.machine = false;
        entry.project = p;
        entry.name = n;
        entry.address.clear();
        entry.address.push_str(address);
        entry.id = id;
        let mut chain = self.names[ix(n)].entries;
        self.chain_push(&mut chain, e);
        self.names[ix(n)].entries = chain;
        self.resources += 1;
        self.own_new(e, l);
    }

    /// `ANNOUNCE` kind 2 on link `l`: the sender as a machine. A second one
    /// on a link replaces the first (SHAPES 7.3).
    pub(crate) fn announce_machine(&mut self, l: u32, m: &Machine<'_>) {
        let p = self.links[ix(l)].project;
        let hash = self.keys.pair(u64::from(p), m.peer);
        let entries = &self.entries;
        let found = self.machine_ix.find(hash, |e| entries[ix(e)].project == p && entries[ix(e)].peer == m.peer);
        let held = found.is_some_and(|e| self.entries[ix(e)].owner == l);
        if !held && !is(self.links[ix(l)].machine) && self.full(l) {
            return;
        }
        let e = match found {
            Some(e) => {
                put_machine(&mut self.entries[ix(e)], m);
                self.claim(e, l);
                e
            }
            None => {
                let e = slot(&mut self.entries, &mut self.free_entries);
                let entry = &mut self.entries[ix(e)];
                entry.live = true;
                entry.machine = true;
                entry.project = p;
                entry.name = NONE;
                entry.peer = m.peer;
                entry.hash = hash;
                put_machine(entry, m);
                self.machine_ix.insert(hash, e);
                let mut chain = self.projects[ix(p)].machines;
                self.chain_push(&mut chain, e);
                self.projects[ix(p)].machines = chain;
                self.projects[ix(p)].uses += 1;
                self.machines += 1;
                self.own_new(e, l);
                e
            }
        };
        let old = self.links[ix(l)].machine;
        if is(old) && old != e {
            self.remove(old);
        }
        if self.entries[ix(e)].owner == l {
            self.links[ix(l)].machine = e;
        }
    }

    /// A new entry's announcer is its link from this step on, so the
    /// link's end drops it however soon it comes (`soft-directory.12`; in
    /// a host keyed by links, "marked seen at once").
    fn own_new(&mut self, e: u32, l: u32) {
        rule!("soft-directory.12", {
            self.own_push(e, l);
        });
    }

    /// A later announcement of entry `e`, on link `l`, takes it over, and
    /// its old announcer's link may no longer drop it
    /// (`soft-directory.11`).
    fn claim(&mut self, e: u32, l: u32) {
        let owner = self.entries[ix(e)].owner;
        if owner == l {
            return;
        }
        if rule!("soft-directory.11", true, off = !is(owner)) {
            if is(owner) {
                self.own_cut(e);
            }
            self.own_push(e, l);
        }
    }

    /// `WITHDRAW` kind 1 on link `l`: its entries of the name go; another
    /// link's stay (`soft-directory.11`).
    pub(crate) fn withdraw(&mut self, l: u32, name: &str) {
        let p = self.links[ix(l)].project;
        let Some(n) = self.name_of(p, name) else { return };
        let mut e = self.names[ix(n)].entries.head;
        while is(e) {
            let next = self.entries[ix(e)].next;
            if rule!("soft-directory.11", self.entries[ix(e)].owner == l, off = true) {
                self.remove(e);
            }
            e = next;
        }
    }

    /// `WITHDRAW` kind 2 on link `l`: its machine goes.
    pub(crate) fn withdraw_machine(&mut self, l: u32) {
        let m = self.links[ix(l)].machine;
        if is(m) {
            self.remove(m);
        }
    }

    /// Entry `e` goes, and its name with its last entry.
    fn remove(&mut self, e: u32) {
        if is(self.entries[ix(e)].owner) {
            self.own_cut(e);
        }
        let entry = &self.entries[ix(e)];
        let (machine, p, n, prev, next, hash) =
            (entry.machine, entry.project, entry.name, entry.prev, entry.next, entry.hash);
        let mut chain = if machine { self.projects[ix(p)].machines } else { self.names[ix(n)].entries };
        self.chain_cut(&mut chain, prev, next);
        if machine {
            self.projects[ix(p)].machines = chain;
            self.machine_ix.remove(hash, e);
            self.machines -= 1;
            self.unuse(p);
        } else {
            self.names[ix(n)].entries = chain;
            self.resources -= 1;
            if !is(chain.head) {
                self.free_name(n);
            }
        }
        self.entries[ix(e)].live = false;
        self.free_entries.push(e);
    }

    /// Name `n`, with no entry left, goes.
    fn free_name(&mut self, n: u32) {
        let name = &mut self.names[ix(n)];
        name.live = false;
        let (hash, p) = (name.hash, name.project);
        self.name_ix.remove(hash, n);
        self.free_names.push(n);
        self.unuse(p);
    }

    // ---- chains

    /// Puts `e` at the end of a name's or project's chain.
    fn chain_push(&mut self, chain: &mut Chain, e: u32) {
        let entry = &mut self.entries[ix(e)];
        entry.prev = chain.tail;
        entry.next = NONE;
        if is(chain.tail) {
            self.entries[ix(chain.tail)].next = e;
        } else {
            chain.head = e;
        }
        chain.tail = e;
        chain.len += 1;
    }

    /// Takes the entry between `prev` and `next` out of a chain.
    fn chain_cut(&mut self, chain: &mut Chain, prev: u32, next: u32) {
        if is(prev) {
            self.entries[ix(prev)].next = next;
        } else {
            chain.head = next;
        }
        if is(next) {
            self.entries[ix(next)].prev = prev;
        } else {
            chain.tail = prev;
        }
        chain.len -= 1;
    }

    /// Puts `e` at the end of link `l`'s owned chain.
    fn own_push(&mut self, e: u32, l: u32) {
        let tail = self.links[ix(l)].owned.tail;
        let entry = &mut self.entries[ix(e)];
        entry.owner = l;
        entry.own_prev = tail;
        entry.own_next = NONE;
        if is(tail) {
            self.entries[ix(tail)].own_next = e;
        } else {
            self.links[ix(l)].owned.head = e;
        }
        self.links[ix(l)].owned.tail = e;
        self.links[ix(l)].owned.len += 1;
    }

    /// Takes `e` off its owner's chain: it has no announcer.
    fn own_cut(&mut self, e: u32) {
        let entry = &mut self.entries[ix(e)];
        let (l, prev, next) = (entry.owner, entry.own_prev, entry.own_next);
        entry.owner = NONE;
        if is(prev) {
            self.entries[ix(prev)].own_next = next;
        } else {
            self.links[ix(l)].owned.head = next;
        }
        if is(next) {
            self.entries[ix(next)].own_prev = prev;
        } else {
            self.links[ix(l)].owned.tail = prev;
        }
        self.links[ix(l)].owned.len -= 1;
        if self.links[ix(l)].machine == e {
            self.links[ix(l)].machine = NONE;
        }
    }

    // ---- reads

    /// The addresses of `name` in link `l`'s project, in the order
    /// announced, and how many.
    pub(crate) fn addresses<'a>(&'a self, l: u32, name: &str) -> (u32, impl Iterator<Item = &'a str> + Clone + 'a) {
        let p = self.links[ix(l)].project;
        let chain = self.name_of(p, name).map_or(NO_CHAIN, |n| self.names[ix(n)].entries);
        (chain.len, self.walk(chain.head).map(|e| e.address.as_str()))
    }

    /// The machines of link `l`'s project, in the order announced, and how
    /// many.
    pub(crate) fn machines(&self, l: u32) -> (u32, impl Iterator<Item = Machine<'_>> + Clone) {
        let p = self.links[ix(l)].project;
        let chain = self.projects[ix(p)].machines;
        (chain.len, self.walk(chain.head).map(machine_of))
    }

    /// The entries of a chain from `head`.
    fn walk(&self, head: u32) -> impl Iterator<Item = &Entry> + Clone {
        let mut e = head;
        core::iter::from_fn(move || {
            if !is(e) {
                return None;
            }
            let entry = &self.entries[ix(e)];
            e = entry.next;
            Some(entry)
        })
    }

    pub(crate) fn counts(&self) -> Counts {
        Counts {
            links: self.link_ix.len(),
            projects: self.project_ix.len(),
            names: self.name_ix.len(),
            resources: self.resources,
            machines: self.machines,
            passed: self.passed,
            beat: self.beat,
        }
    }

    pub(crate) fn views(&self) -> impl Iterator<Item = View<'_>> {
        self.entries.iter().filter(|e| e.live).map(|e| View {
            project: &self.projects[ix(e.project)].text,
            named: if e.machine {
                Named::Machine(machine_of(e))
            } else {
                Named::Resource { name: &self.names[ix(e.name)].text, id: e.id, address: &e.address }
            },
            link: if is(e.owner) { Some(self.links[ix(e.owner)].no) } else { None },
        })
    }

    pub(crate) fn room(&self) -> u64 {
        let mut sum = 0u64;
        let mut add = |n: u64| sum = sum.saturating_add(n);
        add(room(self.projects.capacity()));
        add(room(self.free_projects.capacity()));
        add(room(self.links.capacity()));
        add(room(self.free_links.capacity()));
        add(room(self.names.capacity()));
        add(room(self.free_names.capacity()));
        add(room(self.entries.capacity()));
        add(room(self.free_entries.capacity()));
        for ix in [&self.project_ix, &self.link_ix, &self.name_ix, &self.machine_ix] {
            add(ix.room());
        }
        for list in &self.wheel {
            add(room(list.capacity()));
        }
        for p in &self.projects {
            add(room(p.text.capacity()));
        }
        for n in &self.names {
            add(room(n.text.capacity()));
        }
        for e in &self.entries {
            add(room(e.address.capacity()));
            add(room(e.hashes.capacity()));
        }
        sum
    }
}

/// A machine's numbers and texts into its entry, in the room it had.
fn put_machine(entry: &mut Entry, m: &Machine<'_>) {
    entry.address.clear();
    entry.address.push_str(m.address);
    entry.copies = m.copies;
    entry.room = m.room;
    entry.hashes.clear();
    entry.hashes.extend_from_slice(m.hashes);
}

fn machine_of(e: &Entry) -> Machine<'_> {
    Machine { peer: e.peer, address: &e.address, copies: e.copies, room: e.room, hashes: &e.hashes }
}
