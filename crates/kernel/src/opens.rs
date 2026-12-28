//! The opens that wait for an id (spec/HEAL.md 2.3, "Wired in Node and
//! `io`"). The one Node under `one`, or the front, keeps an [`Opener`] for
//! each call 8 of a name whose id the dir did not hold at boot, carries
//! out what it asks, and steps each store answer (tape kind 5) into it. A
//! name whose id the dir held opens at once, as before.
//!
//! - The opener's 16 bytes are the life's seed with the open's number
//!   mixed in, so a tape replays them and no two servers draw alike.
//! - No opener ticks: `io` drops no store ask in a life, and a new life
//!   makes new openers.
//! - `Found` makes the home group's copy, which proposes the first entry
//!   once it leads with no batch in its log; once that applies, the home
//!   group's Node asks to keep the id, and the open answers once it is
//!   kept. Under `group` the front names the id to the hub (SHAPES 10.3's
//!   kind 14), and the hub hands form 10 to each group's thread.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use wire::num::{ix64, put_varint};
use wire::slot::fnv1a64_on;
use wire::system::{Gate, Member, Settings};
use wire::Reader;

use crate::found::{self, Dir, Founding, Held, In, Known, Opener, Out, Seed};
use crate::home::{Home, Own};
use crate::line::item;
use crate::node::{Fact, Node, NodeOut, IN};

/// A store ask, an effect: its answer comes back to the Node that asked as
/// tape kind 5 of the same form (SHAPES 10.4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoreAsk {
    /// The open's number, which the answer names.
    pub resource: u64,
    /// [`WRITE`], [`CREATE`] or [`KEEP`].
    pub form: u8,
    /// The name.
    pub name: String,
    /// The candidate, or the id to keep.
    pub id: [u8; 16],
}

/// Write the name's resource id file with a candidate, state 1; answered
/// "written".
pub const WRITE: u8 = 1;
/// Create the name in the store with the candidate, only if absent;
/// answered with the id stored.
pub const CREATE: u8 = 2;
/// Write the name's resource id file with the id, state 2; answered
/// "kept".
pub const KEEP: u8 = 3;

/// Where a resource's founding stands on the home group's Node.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum Founds {
    /// Not founded here, or founded and kept: the open may answer.
    #[default]
    No,
    /// Founded here, with the first open's options: the first entry not
    /// yet applied.
    First(Vec<u8>),
    /// The first entry applied, the id asked to be kept.
    Keep,
}

/// The home tables a resource's system records fill (`home.rs`): the home
/// log's, fed by group 0's apply, and each group's own.
#[derive(Debug)]
pub(crate) struct Homes {
    home: Home,
    own: [Own; 2],
}

/// One open waiting for its id.
#[derive(Debug)]
struct Waiting {
    name: String,
    options: Vec<u8>,
    opener: Opener,
}

/// The ids the dir held, the opens waiting, and the front's ids named.
#[derive(Debug, Default)]
pub(crate) struct Opens {
    /// What the dir holds of each name, rising by name: `NodeOpts.ids`,
    /// then each candidate the life asked to write and each id it kept.
    known: Vec<(String, Dir, Held)>,
    /// The names whose id this server holds and has not opened, rising by
    /// name, each with its id: a check of one is early (HEAL 2.13). A
    /// close takes its name out.
    held: Vec<(String, [u8; 16])>,
    /// `NodeOpts.one_box`.
    one_box: bool,
    /// Each open waiting for its id, by its number.
    waiting: BTreeMap<u64, Waiting>,
    /// At the front: each name the line opened, by its number, as the hub
    /// numbers them; and the kind 14 items not yet gathered.
    numbered: BTreeMap<u64, String>,
    named: Vec<u8>,
    /// The number and id of each kind 14 item not yet gathered, and
    /// whether this server founds it.
    naming: Vec<(u64, [u8; 16], bool)>,
    /// On the home group's Node: each open whose home copy may not stand
    /// and has heard of no leader, by its number and id, with the steady
    /// and wall times of its open; then each kind 15 owed, its number and
    /// that wall time (HEAL 2.3, "Wired").
    unled: Vec<(u64, [u8; 16], u64, u64)>,
    said: Vec<(u64, u64)>,
}

/// How long a home copy that may not stand hears of no leader before its
/// open is said to wait for a holder (HEAL 2.3, "Wired").
pub const HOLDER_MS: u64 = 10_000;

impl Opens {
    /// From `NodeOpts.ids` and `NodeOpts.one_box`; `checks` on the Node
    /// that answers a check of a name not open: the one Node or the front.
    pub(crate) fn new(ids: &[Known<'_>], one_box: bool, checks: bool) -> Opens {
        let mut known: Vec<(String, Dir, Held)> = ids.iter().map(|k| (String::from(k.name), k.dir, k.home)).collect();
        known.sort_by(|a, b| a.0.cmp(&b.0));
        known.dedup_by(|a, b| a.0 == b.0);
        let held = known
            .iter()
            .filter_map(|(n, d, _)| match d {
                Dir::Id(id) if checks => Some((n.clone(), *id)),
                _ => None,
            })
            .collect();
        Opens { known, held, one_box, ..Opens::default() }
    }

    /// What the dir holds of `name`, as the life's asks leave it.
    pub(crate) fn known(&self, name: &str) -> Option<(Dir, Held)> {
        let i = self.known.binary_search_by(|k| k.0.as_str().cmp(name)).ok()?;
        self.known.get(i).map(|k| (k.1, k.2))
    }

    /// The dir holds `dir` for `name` once the asks made land: the store
    /// thread does each in order and drops none, so a reopen's opener
    /// reads it (HEAL 2.3, "The wait"). What the journal holds stays as
    /// boot said.
    fn holds(&mut self, name: &str, dir: Dir) {
        match self.known.binary_search_by(|k| k.0.as_str().cmp(name)) {
            Ok(i) => self.known[i].1 = dir,
            Err(i) => self.known.insert(i, (String::from(name), dir, Held::Nothing)),
        }
    }

    /// Whether a check of `name` with field 3 `id` (zero for none) comes
    /// early: its id is held and not open, or its open waits for its id.
    pub(crate) fn early(&self, name: &str, id: &[u8; 16]) -> bool {
        let held = self.held.binary_search_by(|h| h.0.as_str().cmp(name)).ok().and_then(|i| self.held.get(i));
        held.is_some_and(|h| *id == [0; 16] || *id == h.1) || self.waiting.values().any(|w| w.name == name)
    }

    /// The name's id is held: a check of it is early until its open.
    fn hold(&mut self, name: &str, id: [u8; 16]) {
        match self.held.binary_search_by(|h| h.0.as_str().cmp(name)) {
            Ok(i) => self.held[i].1 = id,
            Err(i) => self.held.insert(i, (String::from(name), id)),
        }
    }

    /// A name closed in this life is held no longer (HEAL 2.13).
    pub(crate) fn unhold(&mut self, name: &str) {
        if let Ok(i) = self.held.binary_search_by(|h| h.0.as_str().cmp(name)) {
            self.held.remove(i);
        }
    }

    /// Whether open `number` waited for its id: its opener goes.
    pub(crate) fn drop_waiting(&mut self, number: u64) -> bool {
        self.waiting.remove(&number).is_some()
    }

    /// The number of an open of `name` that waits for its id.
    pub(crate) fn waits(&self, name: &str) -> Option<u64> {
        self.waiting.iter().find(|(_, w)| w.name == name).map(|(&n, _)| n)
    }

    /// At a gather, each kind 15 owed: the open's number and the wall
    /// time of its open.
    pub(crate) fn said(&mut self, items: &mut Vec<u8>) {
        for (number, wall) in core::mem::take(&mut self.said) {
            item(items, wire::line::item::WAITS, |b| {
                put_varint(b, number);
                put_varint(b, wall);
            });
        }
    }

    /// Whether a kind 15 is owed to the next gather.
    pub(crate) fn says(&self) -> bool {
        !self.said.is_empty()
    }

    /// Whether the front holds a kind 14 item for the next gather.
    pub(crate) fn named(&self) -> bool {
        !self.named.is_empty()
    }

    /// At a gather, the front's kind 14 items, last in its list: the hub
    /// takes each, so a name still open whose id was kept opens again at
    /// once, as the hub's line does. One this server founds is held as
    /// its candidate: its keep is the home group's thread's.
    pub(crate) fn gather(&mut self, items: &mut Vec<u8>) {
        items.append(&mut self.named);
        for (number, id, founds) in core::mem::take(&mut self.naming) {
            if let Some(name) = self.numbered.get(&number).filter(|_| !founds).cloned() {
                self.holds(&name, Dir::Id(id));
            }
        }
    }
}

/// The 16 bytes an open's opener draws from: two FNV-1a 64 hashes of the
/// life's seed and the open's number, each low byte first.
fn drawn(seed: &[u8; 16], number: u64) -> [u8; 16] {
    let head = fnv1a64_on(fnv1a64_on(wire::slot::fnv1a64(seed), &number.to_le_bytes()), &[0]);
    let mut d = [0; 16];
    for (half, i) in d.chunks_exact_mut(8).zip([0u8, 1]) {
        half.copy_from_slice(&fnv1a64_on(head, &[i]).to_le_bytes());
    }
    d
}

/// Each record of `bytes`, whole: its varint length, then that many bytes.
fn records(bytes: &[u8]) -> impl Iterator<Item = &[u8]> {
    let mut at = 0;
    core::iter::from_fn(move || {
        let rest = bytes.get(at..).filter(|r| !r.is_empty())?;
        let head = rest.iter().position(|b| b & 0x80 == 0)? + 1;
        let end = head + ix64(Reader::new(rest).varint().ok()?);
        at += end;
        rest.get(..end)
    })
}

/// What an open came to.
pub(crate) enum Came {
    /// Its id is not held yet.
    Wait,
    /// It opens with this id, founding it when `true`.
    Id([u8; 16], bool),
}

impl Node {
    /// An open of `name`, numbered `number`, that is not open here: with
    /// its id at once when the dir held it, else its opener made and its
    /// first ask out.
    pub(crate) fn open_name(&mut self, number: u64, name: &str, options: &[u8], out: &mut NodeOut) -> Came {
        let (dir, home) = self.opens.known(name).unwrap_or((Dir::Nothing, Held::Nothing));
        if let Dir::Id(id) = dir {
            return Came::Id(id, false);
        }
        let fits = self.founding(options, |f| found::check(f, &Seed::none()));
        let draw = drawn(&self.seed, number);
        let (opener, first) = Opener::open(self.now, dir, home, self.opens.one_box, fits, draw, found::Opts::default());
        let w = Waiting { name: String::from(name), options: options.to_vec(), opener };
        self.opens.waiting.insert(number, w);
        self.opener_out(number, first, out)
    }

    /// The founding this server makes of a resource first opened with
    /// `options`, handed to `f`: the founder this server alone, the
    /// settings the options with no code hash and the gate open, two
    /// groups (today's two runs), no seed.
    fn founding<T>(&self, options: &[u8], f: impl FnOnce(&Founding<'_>) -> T) -> T {
        let m = self.machines.get(self.me).expect(IN);
        let founder = Member { peer: m.peer, name: self.member, disk: self.disk, address: &m.address, gone: false };
        let settings = Settings { version: 1, options, hashes: &[], gate: Gate::Open };
        f(&Founding { founder, settings, version: wire::frame::VERSION, groups: 2 })
    }

    /// The home group's first entry, its records and their count
    /// (`genesis-conditional-create.4`; HEAL 2.3, "What the founding
    /// makes"). The check passed at the open, so a refusal is a kernel
    /// fault.
    pub(crate) fn first_entry(&self, options: &[u8], out: &mut Vec<u8>) -> u32 {
        self.founding(options, |f| found::first_entry(f, &Seed::none(), out))
            .expect("kernel: a founding whose check passed makes its first entry (HEAL 2.3)")
    }

    /// Tape kind 5: a store's answer to resource `number`'s ask of `form`,
    /// with the id it names.
    pub(crate) fn stored(&mut self, number: u64, form: u8, id: [u8; 16], out: &mut NodeOut) {
        if let Some(w) = self.opens.waiting.get_mut(&number) {
            let input = match form {
                WRITE => In::Written(id),
                CREATE => In::Stored(id),
                _ => In::Kept(id),
            };
            let next = w.opener.step(self.now, input);
            match self.opener_out(number, next, out) {
                Came::Wait => {}
                Came::Id(id, founds) => self.opened_id(number, id, founds, out),
            }
            return;
        }
        // The home group's Node kept the id it founded: the open may
        // answer, and a reopen opens at once.
        if let Some(r) = self.resources.get_mut(&number).filter(|r| form == KEEP && r.id == id) {
            if r.founds == Founds::Keep {
                r.founds = Founds::No;
                let name = r.name.clone();
                self.opens.holds(&name, Dir::Id(id));
                self.touch(number);
            }
        }
    }

    /// After a copy's fact (HEAL 2.3, "The first entry" and "The apply").
    /// A home copy that founds and gains the lead with no batch in its log
    /// proposes the first entry, before any write. An apply's system
    /// records go to the home tables: group 0's to the home log's and its
    /// own, another group's to its own; the founder's first entry, once
    /// applied, asks to keep the id.
    pub(crate) fn founded(&mut self, number: u64, group: u16, fact: &Fact<'_>, out: &mut NodeOut) {
        match *fact {
            Fact::Gained { tail, .. } if group == 0 => {
                let Some(r) = self.resources.get(&number) else { return };
                let Founds::First(options) = &r.founds else { return };
                if tail.iter().any(|e| !e.data.is_empty()) {
                    return;
                }
                let mut records = Vec::new();
                let count = self.first_entry(options, &mut records);
                let r = self.resources.get_mut(&number).expect(IN);
                r.groups[0].as_mut().expect(IN).g.put_system(&records, count);
            }
            Fact::Apply { entry } => {
                let fx = &self.fx;
                let Some(r) = self.resources.get_mut(&number) else { return };
                if !fx.system.is_empty() {
                    let homes = r.homes.get_or_insert_with(|| {
                        alloc::boxed::Box::new(Homes { home: Home::new(), own: [Own::new(0), Own::new(1)] })
                    });
                    for rec in records(&fx.system) {
                        let bad = "kernel: a system record a log holds reads (spec/HEAL.md 2.2)";
                        if group == 0 {
                            let a = homes.home.apply(entry.index, rec).expect(bad);
                            assert!(
                                a != crate::home::Applied::Again,
                                "kernel: a home log holds one first entry, so a founding record past it is Node's fault \
                                 (spec/HEAL.md 2.2)"
                            );
                        }
                        homes.own[ix64(u64::from(group & 1))].apply(entry.index, rec).expect(bad);
                    }
                    if group == 0 && matches!(r.founds, Founds::First(_)) {
                        r.founds = Founds::Keep;
                        out.stores.push(StoreAsk { resource: number, form: KEEP, name: r.name.clone(), id: r.id });
                    }
                }
            }
            _ => {}
        }
    }

    /// What the opener of open `number` asked: a store ask goes out; an id
    /// ends its wait.
    fn opener_out(&mut self, number: u64, o: Out, out: &mut NodeOut) -> Came {
        let form = match o {
            Out::Write(c) => (WRITE, c),
            Out::Create(c) => (CREATE, c),
            Out::Keep(id) => (KEEP, id),
            Out::Found(id) | Out::Open(id) => {
                let founds = matches!(o, Out::Found(_));
                return Came::Id(id, founds);
            }
            // Across boxes the open waits for a holder: the directories'
            // ask is not wired (HEAL 6). A refusal's words are the owner's
            // (HEAL 2.3, "The seed"): the open waits.
            Out::Lookup | Out::Check | Out::Refuse(_) | Out::Nothing => return Came::Wait,
        };
        let name = self.opens.waiting.get(&number).map(|w| w.name.clone()).expect(IN);
        if form.0 == WRITE {
            self.opens.holds(&name, Dir::Candidate(form.1));
        }
        out.stores.push(StoreAsk { resource: number, form: form.0, name, id: form.1 });
        Came::Wait
    }

    /// Open `number`'s id is held, founded here when `founds`: under
    /// `one` the resource opens with it; at the front its name is held,
    /// and the hub is told (kind 14). An id the opener kept opens a reopen
    /// at once; a founded one is kept once its first entry applies.
    fn opened_id(&mut self, number: u64, id: [u8; 16], founds: bool, out: &mut NodeOut) {
        let w = self.opens.waiting.remove(&number).expect(IN);
        if self.thread.is_none() {
            if !founds {
                self.opens.holds(&w.name, Dir::Id(id));
            }
            self.open_with(number, id, &w.name, &w.options, founds, out);
            return;
        }
        self.opens.hold(&w.name, id);
        self.opens.naming.push((number, id, founds));
        item(&mut self.opens.named, wire::line::item::NAMED, |b| {
            put_varint(b, number);
            b.extend_from_slice(&id);
            b.push(u8::from(founds));
        });
    }

    /// Open `number`'s home copy, of `id`, may not stand: it waits for a
    /// holder once it hears of no leader for [`HOLDER_MS`].
    pub(crate) fn unled(&mut self, number: u64, id: [u8; 16]) {
        self.opens.unled.push((number, id, self.now, self.wall));
    }

    /// At a tick: each home copy on the list that heard of a leader, or
    /// whose open closed, goes from it; one that heard of none for
    /// [`HOLDER_MS`] goes too, and its kind 15 is owed, once.
    pub(crate) fn holders(&mut self) {
        let (d, now, resources) = (self.drive.as_ref().expect(IN), self.now, &self.resources);
        let mut due = Vec::new();
        self.opens.unled.retain(|&(number, id, at, wall)| {
            let view = resources.get(&number).filter(|r| r.id == id).and_then(|_| d.view((id, 0)));
            let waits = view.is_some_and(|v| v.leader.is_none() && !v.leads);
            if waits && now >= at.saturating_add(HOLDER_MS) {
                due.push((number, wall));
                return false;
            }
            waits
        });
        self.opens.said.append(&mut due);
    }

    /// The front's record of call 8 (tape kind 24): an open of a name not
    /// numbered takes the next number, as the hub's does, and its opener
    /// starts when the dir did not hold its id; a close drops its name
    /// from those held (HEAL 2.13). The name goes at the close alone, so a
    /// check the links route here while an open is on its way is early.
    pub(crate) fn front_called(&mut self, open: Option<(&str, &[u8])>, close: Option<u64>, out: &mut NodeOut) {
        if let Some((name, options)) = open {
            if self.opens.numbered.values().any(|n| n == name) {
                return;
            }
            let number = self.next;
            self.next += 1;
            self.opens.numbered.insert(number, String::from(name));
            // A name whose id the dir holds, the hub opened at once: a
            // check of it is early until then.
            if let Came::Id(id, _) = self.open_name(number, name, options, out) {
                self.opens.hold(name, id);
            }
        }
        if let Some(number) = close {
            if let Some(name) = self.opens.numbered.remove(&number) {
                self.opens.unhold(&name);
                self.opens.waiting.remove(&number);
            }
        }
    }
}
