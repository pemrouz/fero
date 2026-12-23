//! The fold of a window's notices one a row (spec/SURFACE.md 5.15, pick
//! 1), which the models of `tests/notices.rs`, `tests/runs.rs` and
//! `tests/window.rs` share: each works out the notices the kernel made
//! before that step, a notice a record, and folds a take's by this rule.

extern crate alloc;

use alloc::collections::BTreeMap;

use kernel::Notice;
use wire::Version;

/// A notice as a test reads it: its flags, row, version and bytes, and with
/// bit 2 its row's bytes before, empty for no row.
pub type Noted = (u8, u32, Version, Option<Vec<u8>>, Option<Vec<u8>>);

/// A notice as the kernel made it before the step, one a record, as much
/// of it as pick 1's fold reads: its flags, row and version.
pub type Made = (u8, u32, Version);

/// A window's notices as the kernel made them before the step, a notice a
/// record, folded one a row by spec/SURFACE.md 5.15's pick 1: one notice
/// for each row they name, in the order of each row's first, with the last
/// one's version and change type; bit 3 when each of them has it; bit 5
/// when the row was there as the last take left it (`then`) and is not now
/// (`now`); none when it was not there then and is not now; and, while
/// something listened, bit 2 and the row as the last take left it, empty
/// for none, on each, and the row's bytes now unless bit 3 or 5.
pub fn one_a_row(
    window: &[Made],
    then: &BTreeMap<u32, Vec<u8>>,
    now: &BTreeMap<u32, Vec<u8>>,
    listened: bool,
) -> Vec<Noted> {
    let mut order = Vec::new();
    let mut rows: BTreeMap<u32, (u8, Version, bool)> = BTreeMap::new();
    for &(flags, row, version) in window {
        let same = flags & Notice::SAME != 0;
        match rows.get_mut(&row) {
            None => {
                order.push(row);
                rows.insert(row, (flags, version, same));
            }
            Some(r) => *r = (flags, version, r.2 && same),
        }
    }
    order
        .into_iter()
        .filter_map(|row| {
            let (last, version, same) = rows[&row];
            let (was, here) = (then.contains_key(&row), now.contains_key(&row));
            assert_eq!(here, last & Notice::GONE == 0, "row {row}: its last record says whether it is there");
            if !was && !here {
                return None;
            }
            let flags = (last & Notice::TYPE)
                | if same { Notice::SAME } else { 0 }
                | if was && !here { Notice::GONE } else { 0 }
                | if listened { Notice::BEFORE } else { 0 };
            let bytes = (listened && flags & (Notice::SAME | Notice::GONE) == 0).then(|| now[&row].clone());
            let before = listened.then(|| then.get(&row).cloned().unwrap_or_default());
            Some((flags, row, version, bytes, before))
        })
        .collect()
}
