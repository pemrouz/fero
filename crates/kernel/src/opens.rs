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
    /// [`WRITE`] to [`LEAVE`].
    pub form: u8,
    /// The name.
    pub name: String,
    /// The candidate, or the table's id.
    pub id: [u8; 16],
    /// The one group of the table that is asked for, or none for the table.
    pub group: Option<u16>,
}

/// Write the candidate into the table's `start` (spec/DISK.md 2.9);
/// answered "written".
pub const WRITE: u8 = 1;
/// Create the name in the store with the candidate, only if absent;
/// answered with the id stored.
pub const CREATE: u8 = 2;
/// Mark the id kept there; answered "kept".
pub const KEEP: u8 = 3;
/// Let the group go (spec/DISK.md 2.14), then ask for its table again as
/// [`WRITE`] does, and answered as that.
pub const GIVE: u8 = 4;
/// Mark the id gone in the store, for good (spec/DROP.md 4); answered with
/// it once the mark is there.
pub const MARK: u8 = 5;
/// Look whether the id is marked gone; answered with it, or with 0.
pub const LOOK: u8 = 6;
/// Free the files of the table, closed here and gone; not answered.
pub const FREE: u8 = 7;
/// Let go of the table, or of the group, which closed here (spec/DISK.md
/// 2.6), unless a later open asked for it; not answered.
pub const LEAVE: u8 = 8;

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
    pub(crate) home: Home,
    pub(crate) own: [Own; 2],
}

impl Homes {
    /// Tables that hold nothing yet.
    pub(crate) fn new() -> Homes {
        Homes { home: Home::new(), own: [Own::new(0), Own::new(1)] }
    }
}

/// One open waiting for its id: its name, its options, its opener, the
/// wall time of its open, and the live server that holds its table, once
/// `io` names one, `""` once it says the table is broken (form 15;
/// spec/DISK.md 2.3, 2.10).
#[derive(Debug)]
pub(crate) struct Waiting {
    pub(crate) name: String,
    options: Vec<u8>,
    opener: Opener,
    wall: u64,
    holder: Option<String>,
}

/// The ids the dir held, the opens waiting, and the front's ids named.
#[derive(Debug, Default)]
pub(crate) struct Opens {
    /// What the dir holds of each name: `NodeOpts.ids`, then each
    /// candidate the life asked to write and each id it kept.
    pub(crate) known: BTreeMap<String, (Dir, Held)>,
    /// The names whose id this server holds and has not opened, each with
    /// its id: a check of one is early (HEAL 2.13). A close takes its name
    /// out (HEAL 2.13).
    pub(crate) held: BTreeMap<String, [u8; 16]>,
    /// `NodeOpts.one_box`.
    one_box: bool,
    /// Each open waiting for its id, by its number: a close drops it.
    pub(crate) waiting: BTreeMap<u64, Waiting>,
    /// At the front: each name the line opened, by its number, as the hub
    /// numbers them; and the kind 14 items not yet gathered.
    numbered: BTreeMap<u64, String>,
    pub(crate) named: Vec<u8>,
    /// The number and id of each kind 14 item not yet gathered, and
    /// whether this server founds it.
    naming: Vec<(u64, [u8; 16], bool)>,
    /// On the home group's Node: each open whose home copy may not stand
    /// and has heard of no leader, by its number and id, with the steady
    /// and wall times of its open; then each kind 15 owed, its number and
    /// the wall time its wait began at (HEAL 2.3, "Wired").
    pub(crate) unled: Vec<(u64, [u8; 16], u64, u64)>,
    pub(crate) said: Vec<(u64, u64)>,
    /// Whether a root call was answered `unknown` with a kind 15: its end
    /// may come yet.
    pub(crate) root_ended: bool,
}

/// How long a home copy that may not stand hears of no leader before its
/// open is said to wait for a holder (HEAL 2.3, "Wired").
pub const HOLDER_MS: u64 = 10_000;

impl Opens {
    /// From `NodeOpts.ids` and `NodeOpts.one_box`; `checks` on the Node
    /// that answers a check of a name not open: the one Node or the front.
    /// A name given twice keeps its first.
    pub(crate) fn new(ids: &[Known<'_>], one_box: bool, checks: bool) -> Opens {
        let known: BTreeMap<String, (Dir, Held)> =
            ids.iter().rev().map(|k| (String::from(k.name), (k.dir, k.home))).collect();
        let held = known.iter().filter(|_| checks).filter_map(|(n, d)| Some((n.clone(), d.0.id()?))).collect();
        Opens { known, held, one_box, ..Opens::default() }
    }

    /// The dir holds `dir` for `name` once the asks made land: the store
    /// thread does each in order and drops none, so a reopen's opener
    /// reads it (HEAL 2.3, "The wait"). What the journal holds stays as
    /// boot said.
    pub(crate) fn holds(&mut self, name: &str, dir: Dir) {
        self.known.entry(String::from(name)).or_insert((dir, Held::Nothing)).0 = dir;
    }

    /// The table `name` is gone: the next open of it finds nothing here.
    pub(crate) fn forget(&mut self, name: &str) {
        self.known.remove(name);
    }

    /// Whether a check of `name` with field 3 `id` (zero for none) comes
    /// early: its id is held and not open, or its open waits for its id.
    pub(crate) fn early(&self, name: &str, id: &[u8; 16]) -> bool {
        self.held.get(name).is_some_and(|h| *id == [0; 16] || id == h) || self.waiting.values().any(|w| w.name == name)
    }

    /// The live server that holds the table `name`'s open waits for, if
    /// `io` named one (spec/DISK.md 2.10).
    pub(crate) fn holder(&self, name: &str) -> Option<&str> {
        self.waiting.values().find(|w| w.name == name)?.holder.as_deref()
    }

    /// Form 15: the live server at `address` holds the table open `number`
    /// waits for, or, with `""`, the table is broken. The open says so each
    /// time (kind 15), and a check of its name is answered `moved` to the
    /// holder from then on (spec/DISK.md 2.3, 2.10).
    pub(crate) fn held_by(&mut self, number: u64, address: &str) {
        let Some(w) = self.waiting.get_mut(&number) else { return };
        w.holder = Some(String::from(address));
        self.said.push((number, w.wall));
    }

    /// At a gather, each kind 15 owed: the open's number and the wall
    /// time its wait began at.
    pub(crate) fn said(&mut self, items: &mut Vec<u8>) {
        for (number, wall) in core::mem::take(&mut self.said) {
            item(items, wire::line::item::WAITS, |b| {
                put_varint(b, number);
                put_varint(b, wall);
            });
        }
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
    found::halves(fnv1a64_on(fnv1a64_on(wire::slot::fnv1a64(seed), &number.to_le_bytes()), &[0]))
}

/// Each record of `bytes`, whole: its varint length, then that many bytes.
pub(crate) fn records(bytes: &[u8]) -> impl Iterator<Item = &[u8]> {
    let mut r = Reader::new(bytes);
    core::iter::from_fn(move || {
        let from = r;
        let len = r.varint().ok()?;
        r.take(len).ok()?;
        Some(r.since(from))
    })
}

impl Node {
    /// An open of `name`, numbered `number`, that is not open here: its
    /// id at once when the dir held it, else its opener made and its first
    /// ask out. What it came to: the id, founded here when `true`, or
    /// `None` while it waits.
    pub(crate) fn open_name(
        &mut self,
        number: u64,
        name: &str,
        options: &[u8],
        out: &mut NodeOut,
    ) -> Option<([u8; 16], bool)> {
        let (dir, home) = self.opens.known.get(name).copied().unwrap_or((Dir::Nothing, Held::Nothing));
        if let Some(id) = dir.id() {
            return Some((id, false));
        }
        let fits = self.founding(options, |f| found::check(f, &Seed::none()));
        let draw = drawn(&self.seed, number);
        let (opener, first) = Opener::open(self.now, dir, home, self.opens.one_box, fits, draw, found::Opts::default());
        let w = Waiting { name: String::from(name), options: options.to_vec(), opener, wall: self.wall, holder: None };
        self.opens.waiting.insert(number, w);
        self.opener_out(number, first, out)
    }

    /// The founding this server makes of a resource first opened with
    /// `options`, handed to `f`: the founder this server alone, the
    /// settings the options (`settings_of`) with no code hash and the gate open, two
    /// groups (today's two runs), no seed.
    fn founding<T>(&self, options: &[u8], f: impl FnOnce(&Founding<'_>) -> T) -> T {
        let m = self.machines.get(self.me).expect(IN);
        let founder = Member { peer: m.peer, name: self.member, disk: self.disk, address: &m.address, gone: false };
        let settings =
            Settings { version: 1, options: &crate::line::settings_of(options), hashes: &[], gate: Gate::Open };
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
        // The candidate this dir held was founded since, and dropped: the
        // open begins again with one of its own.
        let gone = if form == LOOK { self.opens.waiting.remove(&number) } else { None };
        if let Some(w) = gone {
            self.opens.forget(&w.name);
            self.open_name(number, &w.name, &w.options, out);
            return;
        }
        if let Some(w) = self.opens.waiting.get_mut(&number) {
            let input = match form {
                WRITE => In::Written(id),
                CREATE => In::Stored(id),
                _ => In::Kept(id),
            };
            let next = w.opener.step(self.now, input);
            if let Some((id, founds)) = self.opener_out(number, next, out) {
                self.opened_id(number, id, founds, out);
            }
            return;
        }
        if matches!(form, MARK | LOOK) {
            self.drop_stored(number, form, id, out);
            return;
        }
        // The home group's Node kept the id it founded: the open may
        // answer, and a reopen opens at once.
        if let Some(r) =
            self.resources.get_mut(&number).filter(|r| form == KEEP && r.id == id && r.founds == Founds::Keep)
        {
            r.founds = Founds::No;
            let name = r.name.clone();
            self.opens.holds(&name, Dir::Id(id));
            self.touch(number);
        }
        // One lost meanwhile and asked for again hears by this that it is
        // held.
        self.taken_again(number, form, id);
    }

    /// After a copy's fact (HEAL 2.3, "The first entry" and "The apply").
    /// A home copy that founds and gains the lead with no batch in its log
    /// proposes the first entry, before any write. An apply's system
    /// records go to the home tables ([`Node::system_applied`]); the
    /// founder's first entry, once applied, asks to keep the id.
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
            Fact::Apply { entry } if !self.fx.system.is_empty() => {
                self.system_applied(number, group, entry.index);
                let Some(r) = self.resources.get_mut(&number) else { return };
                if group == 0 && matches!(r.founds, Founds::First(_)) {
                    r.founds = Founds::Keep;
                    out.stores.push(StoreAsk {
                        resource: number,
                        form: KEEP,
                        name: r.name.clone(),
                        id: r.id,
                        group: None,
                    });
                }
            }
            _ => {}
        }
    }

    /// The system records in `fx.system`, which group `group`'s entry at
    /// `index` holds, go to the home tables: group 0's to the home log's
    /// and its own, another group's to its own.
    pub(crate) fn system_applied(&mut self, number: u64, group: u16, index: u64) {
        let fx = &self.fx;
        let Some(r) = self.resources.get_mut(&number) else { return };
        let homes = r.homes.get_or_insert_with(|| alloc::boxed::Box::new(Homes::new()));
        for rec in records(&fx.system) {
            let bad = "kernel: a system record a log holds reads (spec/HEAL.md 2.2)";
            if group == 0 {
                let a = homes.home.apply(index, rec).expect(bad);
                let again = "kernel: a home log holds one first entry, so a founding record past it is Node's fault";
                assert!(a != crate::home::Applied::Again, "{again} (spec/HEAL.md 2.2)");
            }
            homes.own[ix64(u64::from(group & 1))].apply(index, rec).expect(bad);
        }
        let of = ix64(u64::from(group & 1));
        if if group == 0 { homes.home.dropping().is_some() } else { homes.own[of].closed() } {
            r.groups[of].as_mut().expect(crate::resource::HELD).g.shut();
            self.drops.seen(number);
        }
        r.hears();
        self.grow_records(number, group, index);
    }

    /// What the opener of open `number` asked: a store ask goes out; an id
    /// ends its wait.
    fn opener_out(&mut self, number: u64, o: Out, out: &mut NodeOut) -> Option<([u8; 16], bool)> {
        let form = match o {
            Out::Write(c) => (WRITE, c),
            Out::Create(c) => (CREATE, c),
            Out::Keep(id) => (KEEP, id),
            Out::Found(id) => return Some((id, true)),
            Out::Open(id) => return Some((id, false)),
            // Across boxes the open waits for a holder: the directories'
            // ask is not wired (HEAL 6). A refusal's words are the owner's
            // (HEAL 2.3, "The seed"): the open waits.
            Out::Lookup | Out::Check | Out::Refuse(_) | Out::Nothing => return None,
        };
        let name = self.opens.waiting.get(&number).map(|w| w.name.clone()).expect(IN);
        if form.0 == WRITE {
            self.opens.holds(&name, Dir::Candidate(form.1));
        }
        out.stores.push(StoreAsk { resource: number, form: form.0, name, id: form.1, group: None });
        None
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
            self.open_with(number, (id, founds), &w.name, &w.options, None, out);
            return;
        }
        self.opens.held.insert(w.name, id);
        self.opens.naming.push((number, id, founds));
        item(&mut self.opens.named, wire::line::item::NAMED, |b| {
            put_varint(b, number);
            b.extend_from_slice(&id);
            b.push(u8::from(founds));
        });
    }

    /// Open `number` closes: whether it waited for its id still, and then its
    /// table is let go.
    pub(crate) fn opener_closed(&mut self, number: u64, out: &mut NodeOut) -> bool {
        let Some(w) = self.opens.waiting.remove(&number) else { return false };
        out.stores.push(StoreAsk { resource: number, form: LEAVE, name: w.name, id: [0; 16], group: None });
        true
    }

    /// At a tick: each home copy on the list that heard of a leader, or
    /// whose open closed, goes from it; one that heard of none for
    /// [`HOLDER_MS`] goes too, and its kind 15 is owed, once, its root
    /// calls answered as at a loss (`lost.rs`).
    pub(crate) fn holders(&mut self, out: &mut NodeOut) {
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
        for &(number, _) in &due {
            self.roots_unknown(number, out);
        }
        self.opens.said.append(&mut due);
    }

    /// The front's record of call 8 (tape kind 24): an open of a name not
    /// numbered takes the next number, as the hub's does, and its opener
    /// starts when the dir did not hold its id; a close drops its name
    /// from those held (HEAL 2.13). The name goes at the close alone, so a
    /// check the links route here while an open is on its way is early.
    /// A table that was dropped is forgotten too, when `gone`.
    pub(crate) fn front_called(&mut self, open: Option<(&str, &[u8])>, close: Option<(u64, bool)>, out: &mut NodeOut) {
        if let Some((name, options)) = open {
            if self.opens.numbered.values().any(|n| n == name) {
                return;
            }
            let number = self.next;
            self.next += 1;
            self.opens.numbered.insert(number, String::from(name));
            // A name whose id the dir holds, the hub opened at once: a
            // check of it is early until then.
            if let Some((id, _)) = self.open_name(number, name, options, out) {
                self.opens.held.insert(String::from(name), id);
            }
        }
        if let Some((number, gone)) = close {
            if let Some(name) = self.opens.numbered.remove(&number) {
                self.opens.held.remove(&name);
                self.opener_closed(number, out);
                if gone {
                    self.opens.forget(&name);
                }
            }
        }
    }
}
