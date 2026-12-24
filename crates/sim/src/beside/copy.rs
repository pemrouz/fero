//! One copy of the group, kept by the kernel's path and by the plain model,
//! and what the two must agree on after each step.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::vec::Vec;

use crate::lead::{Ask, CallId, EndItem, Key, LogEntry, Notice, Path, Plant, StreamOption, TableItem};
use crate::lead_kernel::KernelPath;
use crate::num::len64;
use crate::trace::Trace;

use super::plain::{PlainCopy, Row, Take, Told};
use super::{Seen, With};

/// One copy, kept by both, and its server's stand-in main thread.
#[derive(Debug)]
pub struct Copy {
    pub n: u32,
    pub k: KernelPath,
    pub p: PlainCopy,
    /// The calls handed up whose handler still runs, and whether each ended.
    pub up: Vec<(CallId, bool)>,
    /// The writes handed in so far, which number the next.
    pub handed: u64,
    /// The terms it led in since it was made.
    pub led: Vec<u64>,
    /// It was made from the log of a copy that crashed.
    pub restarted: bool,
    /// The row number of each key a take or a read has named.
    numbers: BTreeMap<Vec<u8>, u32>,
}

impl Copy {
    /// A new copy, whose disk holds `log`. It has applied nothing.
    pub fn new(n: u32, with: With, log: Vec<LogEntry>) -> Copy {
        let option = if with.control { StreamOption::Control } else { StreamOption::Pick };
        let mut k = KernelPath::new_copy(n, 1, option);
        if let Some(id) = with.off {
            k.set_plant(Plant::RuleOff(id));
        }
        let restarted = !log.is_empty();
        let p = PlainCopy::new(n, !with.control, log);
        Copy { n, k, p, up: Vec::new(), handed: 0, led: Vec::new(), restarted, numbers: BTreeMap::new() }
    }

    /// The session its stand-in hands writes in under, which no writer has.
    pub fn hand_session(&self) -> u64 {
        900 + u64::from(self.n)
    }

    /// Both agree on what the copy applied and counted; and on the log end,
    /// which the kernel keeps only on a copy that `leads`.
    /// Hashes them into `t` in the kernel's order, before they are sorted.
    pub fn agrees(&mut self, leads: bool, at: &str, seen: &mut Seen, t: &mut Trace) {
        let at = format!("{at}, copy {}", self.n);
        let (mut rows, mut table): (Vec<Row>, Vec<TableItem>) = Default::default();
        self.k.rows(&mut |k, v, b| rows.push((k.to_vec(), v, b.to_vec())));
        self.k.table(&mut |i| table.push(i));
        for (key, v, bytes) in &rows {
            t.bytes(key);
            t.varint(v.seq);
            t.bytes(bytes);
        }
        t.bytes(format!("{table:?}").as_bytes());
        rows.sort();
        table.sort();
        assert_eq!(self.k.applied(), self.p.applied(), "the applied index, {at}");
        assert_eq!(rows, self.p.rows(), "the applied rows, {at}");
        assert_eq!(table, self.p.table(), "the applied tables, {at}");
        assert_eq!(self.k.tally(), self.p.counts, "the counts, {at}");
        // A value's bytes are SHAPES 4's: an array starts with 9 and its
        // count. No draw makes an array of two items, nor an object whose
        // field `0` is the number 7: a name of one byte, `0`, then kind 5
        // and 7 as a zigzag, 14.
        seen.saw("an array a write made longer", rows.iter().any(|r| r.2[0] == 9 && r.2[1] > 1));
        let spread = [1, b'0', 5, 14];
        seen.saw("bytes spread by a write below them", rows.iter().any(|r| r.2.windows(4).any(|w| w == spread)));
        if !leads {
            return;
        }
        let mut end = Vec::new();
        self.k.log_end(&mut |i| end.push(i));
        t.bytes(format!("{end:?}").as_bytes());
        end.sort();
        assert_eq!(end, self.p.log_end(), "the log end, {at}");
        let keys = end.iter().filter(|i| matches!(i, EndItem::Row { .. })).count();
        seen.saw("a log end of more than 256 keys", keys > 4 * 64);
        let marks = end.iter().filter(|i| matches!(i, EndItem::Mark { .. })).count();
        seen.saw("a log end of more than 32 streams", marks > 32);
    }

    /// Something listens to the rows from now on, or nothing does.
    pub fn listen(&mut self, on: bool) {
        self.k.listen(on);
        self.p.listen(on);
    }

    /// Both take: the same of the rows. Gives each call handed up, and the
    /// term it names.
    pub fn take(&mut self, at: &str, seen: &mut Seen, hash: &mut Trace) -> Vec<(Ask, u64)> {
        let at = format!("a take, {at}, copy {}", self.n);
        let (t, want) = (self.k.take(), self.p.take());
        hash.bytes(format!("{t:?}").as_bytes());
        let in_order = t.again.windows(2).all(|w| w[0].0 < w[1].0);
        assert!(in_order, "the rows to read again come by row number, {at}");
        let mut got = Take { records: t.records, listened: t.listened, ..Take::default() };
        for n in t.notices {
            let key = self.key_of(n.row, &at);
            let Notice { version, remove, gone, same, bytes, before, .. } = n;
            got.notices.push(Told { key, version, remove, gone, same, bytes, before });
        }
        for (row, before) in t.again {
            got.again.push((self.key_of(row, &at), before));
        }
        got.again.sort();
        assert_eq!(got, want, "what it tells, {at}");
        seen.add("a row told to read again", got.again.len());
        seen.add("a row told to read again that was made and removed", {
            let gone = |k: &[u8]| self.p.taken.1.iter().all(|r| r.0 != k);
            got.again.iter().filter(|(k, before)| before.is_none() && gone(k)).count()
        });
        for n in &got.notices {
            let what = match (n.gone, n.same) {
                (true, _) => "a notice of a row removed",
                (_, true) => "a notice of a row left as it was",
                _ => "a notice of a row changed",
            };
            seen.add(what, 1);
            seen.saw("a notice with the row's bytes", n.bytes.is_some());
            seen.saw("a notice with no bytes, as nothing listened", n.before.is_none());
        }
        let rows = len64(&got.notices) + len64(&got.again);
        seen.saw("a take of two records on one row", got.records > rows);
        t.calls.into_iter().map(|up| (up.ask, up.term)).collect()
    }

    /// The key of row number `row`, which stays the key's as long as the
    /// copy lives: `data` keys a server's rows by it.
    fn key_of(&mut self, row: u32, at: &str) -> Vec<u8> {
        let key = self.k.key_at(row).unwrap_or_else(|| panic!("row {row} has no key, {at}"));
        let first = *self.numbers.entry(key.clone()).or_insert(row);
        assert_eq!(first, row, "the row number of {key:?}, {at}");
        key
    }

    /// A pass over the whole table, and a read of each of `keys`, show the
    /// rows as the last take left them.
    pub fn reads(&mut self, keys: &[Key], at: &str, seen: &mut Seen) {
        let at = format!("a read, {at}, copy {}", self.n);
        assert_eq!(self.k.taken(), self.p.taken.0, "the last take, {at}");
        let (mut rows, mut numbered): (Vec<Row>, Vec<_>) = Default::default();
        self.k.read_pass(&mut |n, k, v, b| {
            rows.push((k.to_vec(), v, b.to_vec()));
            numbered.push((n, k.to_vec()));
        });
        rows.sort();
        assert_eq!(rows, self.p.taken.1, "the whole table, {at}");
        assert_eq!(self.k.count(), len64(&rows), "the count of rows, {at}");
        for (n, key) in numbered {
            assert_eq!(self.key_of(n, &at), key, "the key of row {n}, {at}");
        }
        for key in keys {
            let want = self.p.read(key);
            assert_eq!(self.k.read(key), want, "the row of {key:?}, {at}");
            if self.p.moved(key) {
                let kind = if want.is_some() {
                    "a read of a row changed since the take"
                } else {
                    "a read of a row made since the take"
                };
                seen.add(kind, 1);
            }
        }
    }

    /// What the copy counted, before it goes.
    pub fn counted(&self, seen: &mut Seen) {
        let t = self.k.tally();
        for (kind, n) in [
            ("an apply from tail rows", t.from_parts),
            ("an apply from bytes on a leader", t.earlier_from_bytes),
            ("a log end ahead of the applied facts", t.end_differs),
            ("a key only the overlay held", t.overlay_only),
        ] {
            seen.saw(kind, n > 0);
        }
    }
}
