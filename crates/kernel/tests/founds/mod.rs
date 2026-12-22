//! Founding's rows (spec/HEAL.md 2.3, "As built in the kernel"; step G5's
//! founding parts): each row an opener stepped through its answers, or a
//! founding's entries made and read back, and what must come out. A row
//! returns `Err` naming what it found when something else comes out, so a
//! planted mistake can be told by the rows it turns red
//! (`tests/found_plants.rs`).
//!
//! The entries are read back by `wire`'s own readers of a system record
//! and of a record, and fed to `kernel::home::Home` and `Own`, as a copy's
//! apply will feed them. What an entry must hold is worked out here from
//! the page's words alone ([`page_first_entry`], [`page_opening`]): the
//! split of the slots by its formula, and the seed rows by a filter and a
//! stable sort, with nothing of `found.rs`'s.
//!
//! Beside the rows, a drawn world (`world.rs`): two to four openers of one
//! name on one box with one store, some told their settings name another
//! box, with restarts, lost and late answers, and directories that list or
//! not.

#![allow(dead_code)]

pub mod port;
pub mod rows;
pub mod world;

use kernel::found::{Bad, Founding, Held, Opener, Opts, Out, Seed};
use kernel::home::{Home, Own};
use wire::change::{put_change, Type};
use wire::edit::Step as Key;
use wire::num::put_varint;
use wire::record::{put_change_record, put_outcome_record, Body as RecordBody, Numbers, Outcome};
use wire::slot::{slot_of, SLOTS, SLOT_MASK};
use wire::system::{put_group, put_record, Body, Gate, GroupKind, GroupRecord, Member, Settings};
use wire::value::{put_value, Value};
use wire::{Keys, Reader, Refused};

/// Four machines' peer ids, rising: A, the founder in most rows, is the
/// lowest.
pub const A: u64 = 0x0a01;
pub const B: u64 = 0x0b02;
pub const C: u64 = 0x0c03;
pub const D: u64 = 0x0d04;

/// The time most rows open at.
pub const T0: u64 = 10_000;

/// The index of the resource's first entry.
pub const FIRST: u64 = 1;

/// The page's times.
pub const OPTS: Opts = Opts { again_ms: 1_000, look_ms: 100, look_most_ms: 5_000 };

/// Sixteen bytes of `b`: a candidate or an id.
pub const fn id(b: u8) -> [u8; 16] {
    [b; 16]
}

/// `Err(what)` unless `ok`.
pub fn hold(ok: bool, what: &str) -> Result<(), String> {
    if ok {
        Ok(())
    } else {
        Err(what.to_string())
    }
}

/// `Err` naming both unless `got` is `want`.
pub fn same<X: core::fmt::Debug + PartialEq>(what: &str, got: X, want: X) -> Result<(), String> {
    if got == want {
        Ok(())
    } else {
        Err(format!("{what}: got {got:?}, want {want:?}"))
    }
}

/// An opener stepped in a row: each output kept, in order.
pub struct Run {
    pub o: Opener,
    pub outs: Vec<Out>,
}

impl Run {
    /// Opens at `now`, the founding check passed.
    pub fn open(now: u64, dir: kernel::found::Dir, home: Held, one_box: bool, drawn: [u8; 16]) -> Run {
        Run::checked(now, dir, home, one_box, Ok(()), drawn)
    }

    /// Opens at `now` with the founding check's answer `fits`.
    pub fn checked(
        now: u64,
        dir: kernel::found::Dir,
        home: Held,
        one_box: bool,
        fits: Result<(), Bad>,
        drawn: [u8; 16],
    ) -> Run {
        let (o, out) = Opener::open(now, dir, home, one_box, fits, drawn, OPTS);
        Run { o, outs: vec![out] }
    }

    /// The first output.
    pub fn first(&self) -> Out {
        self.outs[0]
    }

    /// Steps `input` in at `now`: its output.
    pub fn step(&mut self, now: u64, input: kernel::found::In) -> Out {
        let out = self.o.step(now, input);
        self.outs.push(out);
        out
    }

    /// Whether any output so far founds, writes a candidate or asks the
    /// store.
    pub fn founds(&self) -> bool {
        self.outs.iter().any(|o| matches!(o, Out::Write(_) | Out::Create(_) | Out::Found(_)))
    }
}

/// What the journal holds of every group in most rows: nothing.
pub fn none_held(_: u16) -> Held {
    Held::Nothing
}

/// A machine's member record: its name and disk from its peer id, a
/// loopback address.
pub fn member(peer: u64) -> Member<'static> {
    let mut name = [b'n'; 16];
    name[8..].copy_from_slice(&peer.to_be_bytes());
    let mut disk = [b'd'; 16];
    disk[8..].copy_from_slice(&peer.to_be_bytes());
    Member { peer, name, disk, address: "127.0.0.1:7001", gone: false }
}

/// The first open's options: an empty object.
const OPTIONS: &[u8] = &[wire::value::OBJECT, 0];

/// One allowed code hash.
const HASHES: &[u8] = &[7; 16];

/// The settings a founding writes in most rows.
pub fn settings() -> Settings<'static> {
    Settings { version: 1, options: OPTIONS, hashes: HASHES, gate: Gate::Open }
}

/// A founding by `founder` of `groups` groups, at version 1.
pub fn founding_by(founder: u64, groups: u16) -> Founding<'static> {
    Founding { founder: member(founder), settings: settings(), version: 1, groups }
}

/// A founding by A of `groups` groups.
pub fn founding(groups: u16) -> Founding<'static> {
    founding_by(A, groups)
}

/// The numbers every seed record carries.
const NUMBERS: Numbers = Numbers { stream: 9, number: 1, floor: 0 };

/// The slot of the row keyed by the number `n`: its `varint`'s hash.
pub fn slot_of_number(n: u64) -> u16 {
    let mut v = Vec::new();
    put_varint(&mut v, n);
    slot_of(&v, SLOT_MASK)
}

/// For each slot, the least number whose row lands in it.
pub fn numbers_by_slot() -> Vec<u64> {
    let mut by = vec![u64::MAX; usize::from(SLOTS)];
    let mut left = usize::from(SLOTS);
    let mut n = 0;
    while left > 0 {
        let s = usize::from(slot_of_number(n));
        if by[s] == u64::MAX {
            by[s] = n;
            left -= 1;
        }
        n += 1;
    }
    by
}

/// A seed row: an insert of the row keyed by the number `n`, its value
/// the bytes `value`, as SHAPES 5.2's record of a data change.
pub fn row_of(n: u64, value: &[u8]) -> Vec<u8> {
    let mut v = Vec::new();
    put_value(&mut v, &Value::Bytes(value.to_vec()));
    let mut bytes = Vec::new();
    put_change(&mut bytes, &[Key::Number(n)], &[], None, Some(&v));
    let mut keys = Keys::new();
    let change = Reader::new(&bytes).change(Type::Insert, false, &mut keys).expect("a change reads");
    let mut out = Vec::new();
    put_change_record(&mut out, 1, &NUMBERS, &change);
    out
}

/// A seed row of the number `n`, its value `k`'s bytes, so two rows of one
/// key differ.
pub fn row(n: u64, k: u64) -> Vec<u8> {
    row_of(n, &k.to_be_bytes())
}

/// A seed: its rows back to back, and each row's slot and bytes in the
/// seed's order.
pub struct Rows {
    pub bytes: Vec<u8>,
    pub rows: Vec<(u16, Vec<u8>)>,
}

impl Rows {
    /// The seed of rows keyed by `numbers`, in that order, the `k`th row's
    /// value `k`.
    pub fn of(numbers: &[u64]) -> Rows {
        let mut bytes = Vec::new();
        let mut rows = Vec::new();
        for (k, &n) in (0u64..).zip(numbers) {
            let r = row(n, k);
            bytes.extend_from_slice(&r);
            rows.push((slot_of_number(n), r));
        }
        Rows { bytes, rows }
    }

    /// A seed with a row in every slot, and a second row in every 7th.
    pub fn every_slot() -> Rows {
        let by = numbers_by_slot();
        let mut numbers: Vec<u64> = by.clone();
        numbers.extend(by.iter().step_by(7));
        Rows::of(&numbers)
    }

    /// The kernel's index of it.
    pub fn seed(&self) -> Seed<'_> {
        Seed::new(&self.bytes).expect("the seed reads")
    }

    /// The page's rows of slots `from` to `to`, by slot rising, a slot's
    /// rows in the seed's order: a filter and a stable sort.
    pub fn share(&self, from: u64, to: u64) -> Vec<Vec<u8>> {
        let mut rows: Vec<&(u16, Vec<u8>)> =
            self.rows.iter().filter(|(s, _)| (from..to).contains(&u64::from(*s))).collect();
        rows.sort_by_key(|(s, _)| *s);
        rows.into_iter().map(|(_, r)| r.clone()).collect()
    }
}

/// The page's split: group `g` of `groups` starts at slot
/// ⌊4,096·g/groups⌋.
pub fn page_first(g: u64, groups: u64) -> u64 {
    4_096 * g / groups
}

/// One record of an entry, read back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Read {
    /// A system record's bytes.
    System(Vec<u8>),
    /// A data change's slot and bytes.
    Row(u16, Vec<u8>),
}

/// An entry's records, back to back, each read by `wire`: a system
/// record, or else a data change.
pub fn read_back(entry: &[u8]) -> Result<Vec<Read>, String> {
    let mut out = Vec::new();
    let mut r = Reader::new(entry);
    while !r.is_done() {
        let start = r;
        let len = r.varint().map_err(|e| format!("a record's length: {e:?}"))?;
        r.take(len).map_err(|e| format!("a record's bytes: {e:?}"))?;
        let bytes = r.since(start);
        match Reader::new(bytes).system_record() {
            Ok(_) => out.push(Read::System(bytes.to_vec())),
            Err(Refused::BadKind) => {
                let mut keys = Keys::new();
                let rec = Reader::new(bytes).record(&mut keys).map_err(|e| format!("a record: {e:?}"))?;
                let RecordBody::Change { change, .. } = rec.body else {
                    return Err("a record that is no data change".to_string());
                };
                out.push(Read::Row(change.slot(SLOT_MASK), bytes.to_vec()));
            }
            Err(e) => return Err(format!("a system record: {e:?}")),
        }
    }
    Ok(out)
}

/// A system record's body, read.
pub fn body(bytes: &[u8]) -> Body<'_> {
    Reader::new(bytes).system_record().expect("read once already").body
}

/// What the page says the home group's first entry holds, against
/// `entry` as `wire` reads it back and `count` as `first_entry` gave it.
pub fn page_first_entry(f: &Founding<'_>, seed: &Rows, entry: &[u8], count: u32) -> Result<(), String> {
    let read = read_back(entry)?;
    let groups = u64::from(f.groups);
    let me = f.founder.peer;
    same("the records it counts", u64::from(count), u64::try_from(read.len()).unwrap())?;
    let systems: Vec<&[u8]> =
        read.iter().filter_map(|r| if let Read::System(b) = r { Some(&b[..]) } else { None }).collect();
    let made = usize::try_from(groups).unwrap();
    same("system records", systems.len(), 5 + made)?;
    hold(read[..systems.len()].iter().all(|r| matches!(r, Read::System(_))), "a seed row before a system record")?;
    // 1. The members: the founder alone.
    let Body::Members(m) = body(systems[0]) else { return Err("the first record is not the members".into()) };
    same("the members", m.iter().collect::<Vec<_>>(), vec![f.founder])?;
    // 2. The settings, as handed in.
    same("the settings", body(systems[1]), Body::Settings(f.settings))?;
    // 3. The slot table, by the page's formula; none for one group.
    let Body::SlotTable(t) = body(systems[2]) else { return Err("the third record is not the slot table".into()) };
    let want: Vec<(u64, u64, u64)> = if groups == 1 {
        Vec::new()
    } else {
        (0..groups).map(|g| (page_first(g, groups), page_first(g + 1, groups) - page_first(g, groups), g)).collect()
    };
    let got: Vec<(u64, u64, u64)> = t.iter().map(|r| (u64::from(r.first), r.len, u64::from(r.group))).collect();
    same("the slot table", got, want)?;
    // 4. The version.
    same("the version", body(systems[3]), Body::Version(f.version))?;
    // 5. A founding record of every group, the home group first, the
    // founder its voter, leader and placement.
    for (g, bytes) in (0u64..).zip(&systems[4..4 + made]) {
        let Body::Group(r) = body(bytes) else { return Err(format!("record {} is not a group record", 4 + g)) };
        let got = (
            u64::from(r.group),
            r.kind,
            r.incarnation,
            r.voters.iter().collect::<Vec<_>>(),
            r.learners.count(),
            r.leader,
            r.placement.iter().collect::<Vec<_>>(),
            r.preferred,
            r.at,
        );
        same("a group record", got, (g, GroupKind::Founding, 0, vec![me], 0, me, vec![me], 0, 0))?;
    }
    // 6. The home group's placement, the founder alone.
    let Body::Placement(p) = body(systems[4 + made]) else {
        return Err("the record after the group records is not the placement".into());
    };
    same("the home group's placement", p.iter().collect::<Vec<_>>(), vec![me])?;
    // 7. The seed rows of the home group's share, and no other.
    let rows: Vec<Vec<u8>> =
        read.iter().filter_map(|r| if let Read::Row(_, b) = r { Some(b.clone()) } else { None }).collect();
    let to = if groups == 1 { 4_096 } else { page_first(1, groups) };
    same("the home group's seed rows", rows, seed.share(0, to))
}

/// What the page says group `g`'s opening holds: its record's placement,
/// then the seed rows of its share by the page's split of `groups`.
pub fn page_opening(
    g: u16,
    groups: u16,
    placement: &[u64],
    seed: &Rows,
    entry: &[u8],
    count: u32,
) -> Result<(), String> {
    let read = read_back(entry)?;
    same("the records it counts", u64::from(count), u64::try_from(read.len()).unwrap())?;
    let Some(Read::System(first)) = read.first() else { return Err("no placement record first".into()) };
    let Body::Placement(p) = body(first) else { return Err("the first record is not a placement".into()) };
    same("the opening's placement", p.iter().collect::<Vec<_>>(), placement.to_vec())?;
    let rows: Vec<Vec<u8>> = read[1..]
        .iter()
        .map(
            |r| if let Read::Row(_, b) = r { Ok(b.clone()) } else { Err("a system record among the rows".to_string()) },
        )
        .collect::<Result<_, _>>()?;
    let (g, n) = (u64::from(g), u64::from(groups));
    same("the group's seed rows", rows, seed.share(page_first(g, n), page_first(g + 1, n)))
}

/// The home table of an entry's system records, all at [`FIRST`].
pub fn home_of(entry: &[u8]) -> Result<Home, String> {
    let mut h = Home::new();
    for r in read_back(entry)? {
        if let Read::System(b) = r {
            h.apply(FIRST, &b).map_err(|e| format!("the home table refused a record: {e:?}"))?;
        }
    }
    Ok(h)
}

/// A group's own table of an entry's system records, at `index`.
pub fn own_of(group: u16, index: u64, entry: &[u8]) -> Result<Own, String> {
    let mut o = Own::new(group);
    for r in read_back(entry)? {
        if let Read::System(b) = r {
            o.apply(index, &b).map_err(|e| format!("a group's table refused a record: {e:?}"))?;
        }
    }
    Ok(o)
}

/// A first entry made by the kernel, with its count.
pub fn first_entry(f: &Founding<'_>, seed: &Seed<'_>) -> Result<(Vec<u8>, u32), String> {
    let mut out = Vec::new();
    let count = kernel::found::first_entry(f, seed, &mut out).map_err(|e| format!("the first entry: {e:?}"))?;
    Ok((out, count))
}

/// A group's opening made by the kernel, with its count.
pub fn opening(h: &Home, g: u16, seed: &Seed<'_>) -> Result<(Vec<u8>, u32), String> {
    let mut out = Vec::new();
    let count = kernel::found::opening(h, g, seed, &mut out).map_err(|e| format!("group {g}'s opening: {e:?}"))?;
    Ok((out, count))
}

/// The whole founding of `groups` groups by `founder` with `seed`, checked
/// against the page: the first entry; the groups `makes` names for the
/// founder (every group but the home group) and for each of `others`
/// (none); each one's opening; and every seed row once, in the group of
/// its slot.
pub fn whole(founder: u64, groups: u16, seed: &Rows, others: &[u64]) -> Result<(), String> {
    let f = founding_by(founder, groups);
    let s = seed.seed();
    let (entry, count) = first_entry(&f, &s)?;
    page_first_entry(&f, seed, &entry, count)?;
    let h = home_of(&entry)?;
    let made: Vec<u16> = kernel::found::makes(&h, founder, none_held).collect();
    same("the groups the founder makes", made.clone(), (1..groups).collect::<Vec<u16>>())?;
    for &p in others {
        same("the groups another machine makes", kernel::found::makes(&h, p, none_held).count(), 0)?;
    }
    let mut landed: Vec<(u16, u16, Vec<u8>)> = Vec::new();
    for r in read_back(&entry)? {
        if let Read::Row(slot, b) = r {
            landed.push((0, slot, b));
        }
    }
    for g in made {
        let (o, count) = opening(&h, g, &s)?;
        page_opening(g, groups, &[founder], seed, &o, count)?;
        for r in read_back(&o)? {
            if let Read::Row(slot, b) = r {
                landed.push((g, slot, b));
            }
        }
    }
    // Every seed row once, in the group the page's split gives its slot.
    same("the seed rows that land", landed.len(), seed.rows.len())?;
    let n = u64::from(groups);
    for (g, slot, _) in &landed {
        let want = (0..n).rev().find(|&k| page_first(k, n) <= u64::from(*slot)).unwrap_or(0);
        same("the group a seed row lands in", u64::from(*g), want)?;
        same("the home table's group of the slot", h.group_of(*slot), *g)?;
    }
    let mut got: Vec<Vec<u8>> = landed.into_iter().map(|(_, _, b)| b).collect();
    let mut want: Vec<Vec<u8>> = seed.rows.iter().map(|(_, b)| b.clone()).collect();
    got.sort();
    want.sort();
    same("the seed rows, each once", got, want)
}

/// A group record, every field given.
#[allow(clippy::too_many_arguments)]
pub fn group_record(
    group: u16,
    kind: GroupKind,
    incarnation: u64,
    voters: &[u64],
    leader: u64,
    placement: &[u64],
    at: u64,
) -> Vec<u8> {
    let mut body = Vec::new();
    let r = GroupRecord { group, incarnation, voters, learners: &[], leader, placement, preferred: 0, kind, at };
    put_group(&mut body, &r);
    let mut out = Vec::new();
    put_record(&mut out, &body, &[]);
    out
}

/// A record of an outcome with no change: a record, but not a data change.
pub fn outcome_record(n: u64) -> Vec<u8> {
    let mut bytes = Vec::new();
    wire::change::put_steps(&mut bytes, &[Key::Number(n)]);
    let steps = Reader::new(&bytes).steps().expect("a row key reads");
    let mut out = Vec::new();
    put_outcome_record(&mut out, 1, &NUMBERS, &steps, Outcome::Nothing);
    out
}

/// `Bad` as a row's text.
pub fn bad(r: Result<u32, Bad>) -> Result<u32, String> {
    r.map_err(|e| format!("{e:?}"))
}

/// A seeded draw: the 64-bit linear congruential generator `homes` uses.
pub struct Draw(pub u64);

impl Draw {
    /// A number below `n`.
    pub fn below(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % n
    }

    /// Whether a one-in-`n` chance came.
    pub fn one_in(&mut self, n: u64) -> bool {
        self.below(n) == 0
    }

    /// Sixteen bytes.
    pub fn bytes(&mut self) -> [u8; 16] {
        let mut b = [0; 16];
        for x in &mut b {
            *x = u8::try_from(self.below(256)).unwrap();
        }
        b
    }
}
