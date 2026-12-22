//! The home records' rows (spec/HEAL.md 2.2, step G5's kernel half): each
//! row a few records applied to `kernel::home::Home` or `Own`, and what the
//! tables must hold. A row returns `Err` naming what it found when a table
//! holds something else, so a planted mistake can be told by the rows it
//! turns red (`tests/home_plants.rs`).
//!
//! Every record goes in as the bytes a log holds, written by `wire`'s own
//! writers of a system record. Beside the rows, a plain model of HEAL 2.2's
//! order rules ([`Model`]), written from the page's words with nothing of
//! the kernel's: it counts each peer's preferred groups by a walk of every
//! record, where the kernel keeps a count.

#![allow(dead_code)]

pub mod rows;

use alloc::collections::BTreeMap;

use kernel::home::{Applied, Home, Own, Record};
use wire::answer::Run;
use wire::system::{
    put_fold, put_group, put_members, put_placement, put_record, put_recover, put_settings, put_settings_taken,
    put_slot_table, put_version, put_version_taken, Gate, GroupKind, GroupRecord, Member, Settings,
};

/// Five machines' peer ids, rising: A is the lowest.
pub const A: u64 = 0x0a01;
pub const B: u64 = 0x0b02;
pub const C: u64 = 0x0c03;
pub const D: u64 = 0x0d04;
pub const E: u64 = 0x0e05;
/// Every machine, rising.
pub const ALL: [u64; 5] = [A, B, C, D, E];

/// The index of the resource's first entry in most rows.
pub const FIRST: u64 = 1;

/// A system record's bytes, as a log holds them, around `body`.
pub fn record(body: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    put_record(&mut out, body, &[]);
    out
}

/// A group record of any kind, every field given.
#[allow(clippy::too_many_arguments)]
pub fn group_record(
    group: u16,
    kind: GroupKind,
    incarnation: u64,
    voters: &[u64],
    learners: &[u64],
    leader: u64,
    placement: &[u64],
    preferred: u64,
    at: u64,
) -> Vec<u8> {
    let mut body = Vec::new();
    put_group(&mut body, &GroupRecord { group, incarnation, voters, learners, leader, placement, preferred, kind, at });
    record(&body)
}

/// Founding's record of group `group`: `voters`, leader the first of them,
/// placement `placement`, incarnation 0, no learner and no preferred
/// member.
pub fn founding(group: u16, voters: &[u64], placement: &[u64]) -> Vec<u8> {
    group_record(group, GroupKind::Founding, 0, voters, &[], voters[0], placement, 0, 0)
}

/// A leader's first placement of group `group`, in no order.
pub fn first_placement(group: u16, incarnation: u64, placement: &[u64]) -> Vec<u8> {
    group_record(group, GroupKind::FirstPlacement, incarnation, &[], &[], 0, placement, 0, 0)
}

/// A leader's update of group `group`.
pub fn update(
    group: u16,
    incarnation: u64,
    voters: &[u64],
    learners: &[u64],
    leader: u64,
    placement: &[u64],
    at: u64,
) -> Vec<u8> {
    group_record(group, GroupKind::Update, incarnation, voters, learners, leader, placement, 0, at)
}

/// A lead hint's record of group `group`: `preferred` alone.
pub fn hint(group: u16, incarnation: u64, preferred: u64) -> Vec<u8> {
    group_record(group, GroupKind::LeadHint, incarnation, &[], &[], 0, &[], preferred, 0)
}

/// A machine's member name and disk id, from its peer id's bytes.
pub fn name_of(peer: u64) -> [u8; 16] {
    let mut n = [b'n'; 16];
    n[8..].copy_from_slice(&peer.to_be_bytes());
    n
}

/// A machine's disk id, from its peer id's bytes.
pub fn disk_of(peer: u64) -> [u8; 16] {
    let mut d = [b'd'; 16];
    d[8..].copy_from_slice(&peer.to_be_bytes());
    d
}

/// The members record: each peer with its address and whether it is gone,
/// rising by peer id as the record must.
pub fn members(list: &[(u64, &str, bool)]) -> Vec<u8> {
    let mut list: Vec<Member<'_>> = list
        .iter()
        .map(|&(peer, address, gone)| Member { peer, name: name_of(peer), disk: disk_of(peer), address, gone })
        .collect();
    list.sort_by_key(|m| m.peer);
    let mut body = Vec::new();
    put_members(&mut body, &list);
    record(&body)
}

/// The settings record: version `version`, options an empty object, one
/// code hash of sixteen bytes of `hash`, the gate open or read-only with
/// its reason.
pub fn settings(version: u64, hash: u8, read_only: Option<&str>) -> Vec<u8> {
    let hashes = [hash; 16];
    let gate = read_only.map_or(Gate::Open, Gate::ReadOnly);
    let options = [wire::value::OBJECT, 0];
    let mut body = Vec::new();
    put_settings(&mut body, &Settings { version, options: &options, hashes: &hashes, gate });
    record(&body)
}

/// The slot table of `runs`: each its first slot, its length and its
/// group; none when every slot is in the home group.
pub fn slots(runs: &[(u16, u64, u16)]) -> Vec<u8> {
    let runs: Vec<Run> = runs.iter().map(|&(first, len, group)| Run { first, len, group }).collect();
    let mut body = Vec::new();
    put_slot_table(&mut body, &runs);
    record(&body)
}

/// The slot table of `groups` groups, each holding an even share of the
/// 4,096 slots in turn, the last the rest.
pub fn even_slots(groups: u16) -> Vec<u8> {
    if groups <= 1 {
        return slots(&[]);
    }
    let share = 4_096 / u64::from(groups);
    let runs: Vec<(u16, u64, u16)> = (0..groups)
        .map(|g| {
            let first = u64::from(g) * share;
            let len = if g + 1 == groups { 4_096 - first } else { share };
            (u16::try_from(first).unwrap(), len, g)
        })
        .collect();
    slots(&runs)
}

/// The version record.
pub fn version(v: u8) -> Vec<u8> {
    let mut body = Vec::new();
    put_version(&mut body, v);
    record(&body)
}

/// A fold version record.
pub fn fold(schedule: u64, fold: u64) -> Vec<u8> {
    let mut body = Vec::new();
    put_fold(&mut body, schedule, fold);
    record(&body)
}

/// A settings version taken up.
pub fn settings_taken(v: u64) -> Vec<u8> {
    let mut body = Vec::new();
    put_settings_taken(&mut body, v);
    record(&body)
}

/// A resource version taken up.
pub fn version_taken(v: u8) -> Vec<u8> {
    let mut body = Vec::new();
    put_version_taken(&mut body, v);
    record(&body)
}

/// A recover of group `group`.
pub fn recover(group: u16, incarnation: u64, kept: &[u64]) -> Vec<u8> {
    let mut body = Vec::new();
    put_recover(&mut body, group, incarnation, kept);
    record(&body)
}

/// A group's placement record.
pub fn placement(peers: &[u64]) -> Vec<u8> {
    let mut body = Vec::new();
    put_placement(&mut body, peers);
    record(&body)
}

/// The resource's first entry, at [`FIRST`], as founding writes it at one
/// voter, machine A: the members (A alone), the settings, an even slot
/// table of `groups` groups, version 1, and a founding record for each
/// group, A its only voter and its placement.
pub fn first_entry(groups: u16) -> Vec<Vec<u8>> {
    let mut entry =
        vec![members(&[(A, "127.0.0.1:7001", false)]), settings(1, 1, None), even_slots(groups), version(1)];
    entry.extend((0..groups).map(|g| founding(g, &[A], &[A])));
    entry
}

/// A home table that took [`first_entry`] of `groups` groups.
pub fn founded(groups: u16) -> Result<Home, String> {
    let mut h = Home::new();
    for r in first_entry(groups) {
        apply(&mut h, FIRST, &r)?;
    }
    Ok(h)
}

/// One record into the home table: `Err` when it is refused.
pub fn apply(h: &mut Home, index: u64, record: &[u8]) -> Result<Applied, String> {
    h.apply(index, record).map_err(|e| format!("a record at {index} refused: {e:?}"))
}

/// One record into a group's own records: `Err` when it is refused.
pub fn own(o: &mut Own, index: u64, record: &[u8]) -> Result<Applied, String> {
    o.apply(index, record).map_err(|e| format!("a record at {index} refused: {e:?}"))
}

/// Group `group`'s record, or `Err`.
pub fn rec(h: &Home, group: u16) -> Result<Record<'_>, String> {
    h.record(group).ok_or_else(|| format!("group {group} has no record"))
}

/// A check: `Err(what)` when false.
pub fn hold(ok: bool, what: &str) -> Result<(), String> {
    if ok {
        Ok(())
    } else {
        Err(what.to_string())
    }
}

/// `Err` with both sides when they differ.
pub fn same<X: core::fmt::Debug + PartialEq>(what: &str, got: X, want: X) -> Result<(), String> {
    if got == want {
        Ok(())
    } else {
        Err(format!("{what}: got {got:?}, want {want:?}"))
    }
}

pub type Row = fn() -> Result<(), String>;

/// One group's record in the plain model.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Kept {
    pub incarnation: u64,
    pub voters: Vec<u64>,
    pub learners: Vec<u64>,
    pub leader: u64,
    pub placement: Vec<u64>,
    pub placed: bool,
    pub preferred: u64,
    pub at: u64,
}

/// A group record as the model takes it.
#[derive(Clone, Debug)]
pub struct Said {
    pub group: u16,
    pub kind: GroupKind,
    pub incarnation: u64,
    pub voters: Vec<u64>,
    pub learners: Vec<u64>,
    pub leader: u64,
    pub placement: Vec<u64>,
    pub preferred: u64,
    pub at: u64,
}

impl Said {
    /// Its bytes.
    pub fn bytes(&self) -> Vec<u8> {
        group_record(
            self.group,
            self.kind,
            self.incarnation,
            &self.voters,
            &self.learners,
            self.leader,
            &self.placement,
            self.preferred,
            self.at,
        )
    }
}

/// HEAL 2.2's group records, in the page's words: each kind's apply, with
/// a peer's preferred groups counted by a walk of every record.
#[derive(Clone, Debug, Default)]
pub struct Model {
    pub first: Option<u64>,
    pub groups: BTreeMap<u16, Kept>,
}

impl Model {
    /// How many groups' records name `peer` preferred member.
    pub fn count(&self, peer: u64) -> u32 {
        u32::try_from(self.groups.values().filter(|k| k.preferred == peer).count()).unwrap()
    }

    /// Any record at `index` that is not a group record: it may be the
    /// first entry's.
    pub fn other(&mut self, index: u64) {
        self.first.get_or_insert(index);
    }

    /// A group record at `index`.
    pub fn group(&mut self, index: u64, s: &Said) {
        let first = *self.first.get_or_insert(index);
        if s.kind == GroupKind::Founding {
            // Only in the resource's first entry, and only once.
            if index == first && !self.groups.contains_key(&s.group) {
                self.groups.insert(
                    s.group,
                    Kept {
                        incarnation: s.incarnation,
                        voters: s.voters.clone(),
                        learners: s.learners.clone(),
                        leader: s.leader,
                        placement: s.placement.clone(),
                        placed: false,
                        preferred: s.preferred,
                        at: s.at,
                    },
                );
            }
            return;
        }
        // A group with no record, or an entry of a lower incarnation:
        // nothing.
        let Some(k) = self.groups.get(&s.group).cloned() else { return };
        if s.incarnation < k.incarnation {
            return;
        }
        let mut k = k;
        match s.kind {
            GroupKind::FirstPlacement => {
                // Taken once, while the record holds none, and only when
                // it names more machines.
                if k.placed || s.placement.len() <= k.placement.len() {
                    return;
                }
                k.placed = true;
                // Least preferred first, as the table stands before this
                // record, then the lower peer id.
                let mut p = s.placement.clone();
                p.sort_by_key(|&m| (self.count(m), m));
                if k.preferred == 0 || !p.contains(&k.preferred) {
                    k.preferred = p[0];
                }
                k.placement = p;
            }
            GroupKind::Update => {
                let raise = s.incarnation > k.incarnation;
                if !raise && s.at <= k.at {
                    return;
                }
                k.voters = s.voters.clone();
                k.learners = s.learners.clone();
                k.leader = s.leader;
                k.at = s.at;
                k.incarnation = s.incarnation;
                if raise || s.placement.len() >= k.placement.len() {
                    // Picked again only once the member has left the
                    // placement: named before, and not now.
                    let named = k.placement.contains(&k.preferred);
                    k.placement = s.placement.clone();
                    if k.preferred != 0 && named && !k.placement.contains(&k.preferred) {
                        k.preferred = k.placement[0];
                    }
                }
            }
            GroupKind::LeadHint => k.preferred = s.preferred,
            GroupKind::Founding => unreachable!(),
        }
        self.groups.insert(s.group, k);
    }

    /// `Err` naming the first place where `h` differs from the model.
    pub fn check(&self, h: &Home) -> Result<(), String> {
        same("the first entry", h.first(), self.first)?;
        for g in 0..=16u16 {
            let got = h.record(g).map(|r| Kept {
                incarnation: r.incarnation,
                voters: r.voters.to_vec(),
                learners: r.learners.to_vec(),
                leader: r.leader,
                placement: r.placement.to_vec(),
                placed: r.placed,
                preferred: r.preferred,
                at: r.at,
            });
            same(&format!("group {g}'s record"), got.as_ref(), self.groups.get(&g))?;
            same(
                &format!("group {g}'s preferred member"),
                h.preferred(g),
                self.groups.get(&g).map_or(0, |k| k.preferred),
            )?;
            same(&format!("group {g}'s incarnation"), h.incarnation(g), self.groups.get(&g).map(|k| k.incarnation))?;
        }
        for p in ALL {
            same(&format!("groups that prefer {p:#x}"), h.prefers(p), self.count(p))?;
        }
        Ok(())
    }
}

/// A seeded source: the next number below `n`.
pub struct Draw(pub u64);

impl Draw {
    pub fn below(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % n
    }

    /// Some machines, one or more, in a drawn order, none twice.
    pub fn some(&mut self, at_least: u64) -> Vec<u64> {
        let mut pool = ALL.to_vec();
        let n = at_least + self.below(6 - at_least);
        let mut out = Vec::new();
        for _ in 0..n.min(5) {
            let k = usize::try_from(self.below(u64::try_from(pool.len()).unwrap())).unwrap();
            out.push(pool.remove(k));
        }
        out
    }

    /// A group record of a drawn kind for one of groups 0 to 9 (8 and 9
    /// have no record), valid by SHAPES 8's table of kinds.
    pub fn said(&mut self) -> Said {
        let group = u16::try_from(self.below(10)).unwrap();
        let incarnation = [0, 0, 0, 0, 0, 1, 1, 2][usize::try_from(self.below(8)).unwrap()];
        let kind = match self.below(10) {
            0 => GroupKind::Founding,
            1..=3 => GroupKind::FirstPlacement,
            4..=7 => GroupKind::Update,
            _ => GroupKind::LeadHint,
        };
        let mut s = Said {
            group,
            kind,
            incarnation,
            voters: Vec::new(),
            learners: Vec::new(),
            leader: 0,
            placement: Vec::new(),
            preferred: 0,
            at: 0,
        };
        match kind {
            GroupKind::Founding => {
                s.voters = vec![A];
                s.leader = A;
                s.placement = vec![A];
            }
            GroupKind::FirstPlacement => s.placement = self.some(1),
            GroupKind::Update => {
                let mut config = self.some(1);
                let learners =
                    config.split_off(usize::try_from(self.below(u64::try_from(config.len()).unwrap())).unwrap() + 1);
                s.leader = config[0];
                s.voters = config;
                s.voters.sort_unstable();
                s.learners = learners;
                s.learners.sort_unstable();
                s.placement = self.some(1);
                s.at = 1 + self.below(40);
            }
            GroupKind::LeadHint => s.preferred = ALL[usize::try_from(self.below(5)).unwrap()],
        }
        s
    }
}
