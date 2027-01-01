//! The home records in force, given back as a log writes them, for a
//! save's table 9 (SHAPES 9): a table fed them equals the one that gave
//! them.

use alloc::vec::Vec;

use wire::system::{
    put_drop, put_fold, put_group, put_placement, put_record, put_recover, put_settings, put_settings_taken,
    put_slot_table, put_version, put_version_taken, DropStep, Gate, GroupKind, GroupRecord,
};

use super::{Home, Own};

impl Home {
    /// The records in force, put after `out`, each at the index of the
    /// resource's first entry: the members, the settings, the slot table,
    /// the version, each group's, by its number, then its drop's.
    pub fn records(&self, out: &mut Vec<(u64, Vec<u8>)>) {
        let Some(first) = self.first else { return };
        let mut put = |r| out.push((first, r));
        if !self.record.is_empty() {
            put(self.record.clone());
        }
        if let Some(s) = &self.settings {
            let gate = if s.read_only { Gate::ReadOnly(&s.reason) } else { Gate::Open };
            let s = wire::system::Settings { version: s.version, options: &s.options, hashes: &s.hashes, gate };
            put(record(|b| put_settings(b, &s)));
        }
        if !self.runs.is_empty() {
            put(record(|b| put_slot_table(b, &self.runs)));
        }
        if self.version != 0 {
            put(record(|b| put_version(b, self.version)));
        }
        for (group, r) in self.groups() {
            let g = GroupRecord {
                group,
                incarnation: r.incarnation,
                voters: r.voters,
                learners: r.learners,
                leader: r.leader,
                placement: r.placement,
                preferred: r.preferred,
                kind: GroupKind::Saved { placed: r.placed },
                at: r.at,
            };
            put(record(|b| put_group(b, &g)));
        }
        if let Some(d) = &self.dropping {
            let told = d.told.iter().map(|&group| DropStep::Told(group));
            for step in core::iter::once(DropStep::Closed).chain(told).chain(d.gone.then_some(DropStep::Gone)) {
                put(record(|b| put_drop(b, step)));
            }
        }
    }
}

impl Own {
    /// The records in force, put after `out`, each at its entry's index, in
    /// any order.
    pub fn records(&self, out: &mut Vec<(u64, Vec<u8>)>) {
        if let Some(f) = self.fold {
            out.push((f.index, record(|b| put_fold(b, f.schedule, f.fold))));
        }
        if let Some((v, index)) = self.version {
            out.push((index, record(|b| put_version_taken(b, v))));
        }
        if let Some((v, index)) = self.settings {
            out.push((index, record(|b| put_settings_taken(b, v))));
        }
        if !self.placement.is_empty() {
            out.push((self.placed, record(|b| put_placement(b, &self.placement))));
        }
        if self.incarnation != 0 {
            out.push((self.recovered, record(|b| put_recover(b, self.group, self.incarnation, &self.kept))));
        }
        if let Some(index) = self.closed {
            out.push((index, record(|b| put_drop(b, DropStep::Closed))));
        }
    }
}

/// A system record as a log holds it, its body `write`'s.
fn record(write: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
    let (mut body, mut out) = (Vec::new(), Vec::new());
    write(&mut body);
    put_record(&mut out, &body, &[]);
    out
}
