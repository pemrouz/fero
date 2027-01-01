//! The read of a log file's rows (spec/SHELL.md 2.5, spec/DISK.md 2.3
//! step 2): `journal.3`, `.4`, `.5` and `.17`, for the take.
//!
//! A segment's rows are read from a chain number on, each one more than
//! the last, never past the segment's end where the next one's name says
//! it (`.4`); the last segment of an open range to where its chain stops
//! (`.3`), where a look past the bad bytes tells a torn end, cut (`.5`),
//! from a row that cannot be read with whole rows after it. A file whose
//! kind or version cannot be read is refused (`.17`).

use std::collections::BTreeSet;

use kernel::Row;
use rule::rule;
use wire::file::Header;
use wire::journal::{kind, Row as WireRow, ROW_HEAD};
use wire::tape::Group;
use wire::Reader;

use crate::segment::HEAD;
use crate::Refused;

/// Why a read refused a table's files. Each has its SHAPES 11.7 name since V5-59
/// (SHELL 2.14): [`Refusal::named`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// A flush failed in an earlier start (`journal.12`), or a file is
    /// another root's.
    Condemned(String),
    /// A file whose kind or version cannot be read (`journal.17`): its
    /// path.
    Version(String),
    /// Groups whose log cannot be trusted (`journal.16`, `.8`).
    Tainted {
        /// The groups, sorted.
        groups: Vec<([u8; 16], u16)>,
        /// What was found.
        why: String,
    },
}

impl Refusal {
    /// The refusal by its SHAPES 11.7 name, with a sentence for the
    /// person who reads it: `dir-condemned` (129), `dir-version` (131) or
    /// `group-tainted` (130). The process stops on it with its number in
    /// its sentence and exit status 1 (SHELL 2.14).
    #[must_use]
    pub fn named(&self) -> Refused {
        match self {
            Refusal::Condemned(why) => Refused::dir_condemned(format!(
                "the log cannot be read as one root's, and its repair is not built yet: {why}"
            )),
            Refusal::Version(path) => {
                Refused::dir_version(format!("this server cannot read the kind or the version of the file {path}"))
            }
            Refusal::Tainted { groups, why } => {
                let names: Vec<String> = groups
                    .iter()
                    .map(|(resource, group)| {
                        let head: String = resource.iter().take(4).map(|b| format!("{b:02x}")).collect();
                        format!("{head}../{group}")
                    })
                    .collect();
                Refused::group_tainted(format!(
                    "{why}; the log of {} cannot be trusted, and its repair is not built yet",
                    if names.is_empty() { "a group".to_string() } else { names.join(", ") }
                ))
            }
        }
    }
}

/// What a file's header reads as.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Head {
    /// It does not read whole: torn, or no header.
    Torn,
    /// It reads, of the kind and version asked.
    Good(Header),
    /// It reads whole, but of another kind or version (`.17`).
    Other,
}

/// Reads a header strictly; one that reads whole with another kind or
/// version is [`Head::Other`] (`.17`; its off form takes it as good).
pub(crate) fn head_of(bytes: &[u8], kind: u8, version: u16) -> Head {
    match Reader::new(bytes).file_header(kind, version) {
        Ok(h) => Head::Good(h),
        Err(wire::file::Bad::FileKind | wire::file::Bad::Version) => {
            let k = bytes.get(4).copied().unwrap_or(0);
            let v = bytes.get(5..7).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]));
            match Reader::new(bytes).file_header(k, v) {
                Ok(h) => {
                    if rule!("journal.17", true, off = false) {
                        Head::Other
                    } else {
                        Head::Good(h)
                    }
                }
                Err(_) => Head::Torn,
            }
        }
        Err(_) => Head::Torn,
    }
}

/// The group a row's head names, when its head reads: 40 bytes there and
/// a kind a read knows.
fn group_of_head(bytes: &[u8]) -> Option<Group> {
    let head = bytes.get(..usize::try_from(ROW_HEAD).unwrap_or(40))?;
    if !(kind::ENTRY..=kind::CUT).contains(head.first()?) {
        return None;
    }
    let resource: [u8; 16] = head.get(16..32)?.try_into().ok()?;
    let group = u16::from_le_bytes(head.get(32..34)?.try_into().ok()?);
    Some(Group { resource, group })
}

/// One segment as a read found it: its first chain number, its bytes, and
/// how many at their end are known to be zeros, where no row begins; or the
/// rest of one from row `n` on (`rest`), whose head was read apart.
pub(crate) struct Found {
    pub(crate) n: u64,
    pub(crate) rest: bool,
    pub(crate) bytes: Vec<u8>,
    pub(crate) blank: usize,
}

impl Found {
    /// Its rows, when its head, if it is here, reads with its own chain number.
    fn rows(&self) -> Option<Reader<'_>> {
        let mut r = Reader::new(&self.bytes);
        (self.rest || r.journal_segment().is_ok_and(|s| s.first == self.n)).then_some(r)
    }

    /// Whether its head reads with its own chain number, and so does its
    /// first row.
    pub(crate) fn has_row(&self) -> bool {
        self.rows().is_some_and(|mut r| r.log_row().is_ok_and(|row| row.chain == self.n))
    }
}

/// Rows read so far, and the rows that could not be read.
#[derive(Default)]
pub(crate) struct Read {
    pub(crate) rows: Vec<Row>,
    pub(crate) bad: Vec<(u64, Option<Group>)>,
    /// The groups of rows the look found past a bad row, by its chain
    /// number.
    pub(crate) past: Vec<(u64, ([u8; 16], u16))>,
}

/// The least row's bytes: a cut row's head and body (SHAPES 6.3, 6.5).
const LEAST: u64 = ROW_HEAD as u64 + 16;

/// The look past a bad row at chain `bad` (SHELL 2.5): the groups of the
/// rows that read whole after it, in `rest` (its segment from the bad
/// row's first byte, the last `blank` of them known zeros) and in the folder's
/// `later` segments, from their heads. A look only: no row it finds is read on. A row counts when its
/// chain number is above `bad` and no higher than rows of the least size
/// could reach in the bytes between; in a later segment, from its first
/// chain number. When the bad row's head reads, only its batch is torn, and
/// the look starts past its length: a user's value inside the batch may hold
/// a row's bytes. So it does past each row torn the same way that follows on
/// it, since that one starts where a row must. None found: a torn end.
fn rows_past((rest, blank): (&[u8], usize), bad: u64, later: &[Found]) -> Vec<([u8; 16], u16)> {
    let mut groups = BTreeSet::new();
    let mut r = Reader::new(rest);
    let mut start = 1;
    for chain in bad.. {
        match r.log_row() {
            Ok(row) if row.chain == chain && !whole(&row) => {
                start = rest.len() - usize::try_from(r.left()).unwrap_or(0);
            }
            _ => break,
        }
    }
    look((rest, blank), start, (bad + 1, bad), &mut groups);
    later.iter().for_each(|seg| look_in(seg, &mut groups));
    groups.into_iter().collect()
}

/// The look through the whole of `seg`, whatever its head says.
fn look_in(seg: &Found, groups: &mut BTreeSet<([u8; 16], u16)>) {
    let rows = seg.bytes.get(usize::try_from(HEAD).unwrap_or(45)..).unwrap_or_default();
    look((rows, seg.blank), 0, (seg.n, seg.n), groups);
}

/// The rows of `bytes` that read whole from byte `start` on, each with a
/// chain number of at least `low` and at most `base` plus one for each
/// least row's bytes before it; each found is stepped past by its length.
fn look((bytes, blank): (&[u8], usize), start: usize, (low, base): (u64, u64), groups: &mut BTreeSet<([u8; 16], u16)>) {
    let (mut at, end) = (start, bytes.len().saturating_sub(blank));
    while let Some(skip) = bytes.get(at..end).and_then(|b| b.iter().position(|k| (kind::ENTRY..=kind::CUT).contains(k)))
    {
        at += skip;
        let rest = bytes.get(at..).unwrap_or_default();
        let mut r = Reader::new(rest);
        let reach = base.saturating_add(u64::try_from(at).unwrap_or(u64::MAX) / LEAST);
        match r.log_row() {
            Ok(row) if (low..=reach).contains(&row.chain) && whole(&row) => {
                groups.insert((row.group.resource, row.group.group));
                at += rest.len() - usize::try_from(r.left()).unwrap_or(0);
            }
            _ => at += 1,
        }
    }
}

/// Reads one segment's rows, to chain `ends` when the segment has one, else
/// to where its chain stops, with a look past that place through the rest
/// and the folder's `later` segments. Every row is checked, and those `ours`
/// names are kept. Gives the next chain: at or below `ends` with no bad row
/// told, its rows stop there with nothing after them.
pub(crate) fn read_segment(
    seg: &Found,
    ends: Option<u64>,
    later: &[Found],
    ours: impl Fn(&WireRow<'_>) -> bool,
    read: &mut Read,
) -> u64 {
    let end = rule!("journal.4", ends, off = None);
    let mut next = seg.n;
    let Some(mut r) = seg.rows() else {
        // The head is flushed before the file has its name, so one that
        // does not read is damage, once a row is in the file or after it.
        let mut groups = BTreeSet::new();
        look_in(seg, &mut groups);
        later.iter().for_each(|seg| look_in(seg, &mut groups));
        if end.is_some() || !groups.is_empty() {
            read.bad.push((next, None));
            read.past.extend(groups.into_iter().map(|g| (next, g)));
        }
        return next;
    };
    while end.is_none_or(|e| next <= e) {
        let mut probe = r;
        match probe.log_row() {
            Ok(row) if row.chain == next && whole(&row) => {
                read.rows.extend(ours(&row).then(|| Row::of(&row)).flatten());
                r = probe;
                next += 1;
            }
            Ok(_) | Err(_) => {
                if end.is_some() {
                    if r.rest().iter().all(|&b| b == 0) {
                        break;
                    }
                    // `.16`: a row that cannot be read inside a segment that
                    // has an end; the look names the groups of the rows
                    // after it there.
                    read.bad.push((next, group_of_head(r.rest())));
                    read.past.extend(rows_past((r.rest(), seg.blank), next, &[]).into_iter().map(|g| (next, g)));
                    break;
                }
                // The newest folder's last segment: the chain stops here
                // (`.3`), never carried on past a bad row.
                if !rule!("journal.3", true, off = skip_bad(&mut r)) {
                    next += 1;
                    continue;
                }
                // A look past it: whole rows after it make it a row that
                // cannot be read (`.16`), with nothing after it the end is
                // torn and cut (`.5`).
                let past = rows_past((r.rest(), seg.blank), next, later);
                if !past.is_empty() {
                    read.bad.push((next, group_of_head(r.rest())));
                    read.past.extend(past.into_iter().map(|g| (next, g)));
                    break;
                }
                let cut =
                    rule!("journal.5", true, off = r.rest().iter().all(|&b| b == 0) || r.left() < u64::from(ROW_HEAD));
                if !cut {
                    read.bad.push((next, group_of_head(r.rest())));
                }
                break;
            }
        }
    }
    next
}

/// Whether a row a read took is whole: an entry's batch under
/// its own checksum too (SHAPES 6.3: every byte a read trusts sits under
/// one), so a row torn inside its batch ends the chain as a torn head
/// does.
pub(crate) fn whole(row: &WireRow<'_>) -> bool {
    row.entry().and_then(|e| e.batch).is_none_or(|b| wire::batch::check(b).is_ok())
}

/// `.3`'s off form: a bad row skipped by its length, the read carried on.
/// False when it skipped one.
#[cfg_attr(not(feature = "switch"), allow(dead_code))]
fn skip_bad(r: &mut Reader<'_>) -> bool {
    let rest = r.rest();
    let Some(len) = rest.get(4..8).and_then(|b| b.try_into().ok()).map(u32::from_le_bytes) else { return true };
    let skip = u64::from(ROW_HEAD) + u64::from(len);
    if skip > r.left() || rest.iter().all(|&b| b == 0) {
        return true;
    }
    r.take(skip).is_err()
}

#[cfg(test)]
mod tests {
    use super::*;

    const G: Group = Group { resource: [2; 16], group: 1 };

    /// A hard-state row of chain `chain`, 64 bytes.
    fn hard(chain: u64) -> Vec<u8> {
        let mut out = Vec::new();
        let body = [0u8; 24];
        wire::journal::put_row(&mut out, &WireRow { kind: kind::TERM_VOTE, chain, group: G, body: &body });
        out
    }

    #[test]
    fn the_look_finds_a_whole_row_only_within_reach() {
        // A row at byte 112 past a bad row at chain 10 can be at most two
        // least rows on: chain 12.
        let mut bytes = vec![0u8; 112];
        bytes.extend(hard(12));
        assert_eq!(rows_past((&bytes, 0), 10, &[]), vec![(G.resource, G.group)]);
        let mut far = vec![0u8; 112];
        far.extend(hard(13));
        assert!(rows_past((&far, 0), 10, &[]).is_empty(), "a chain number past reach is not a row after it");
        let mut low = vec![0u8; 112];
        low.extend(hard(10));
        assert!(rows_past((&low, 0), 10, &[]).is_empty(), "a row of the bad chain number or below is not after it");
        let torn = hard(11);
        let mut cut_short = vec![0u8; 56];
        cut_short.extend(torn.get(..50).unwrap_or_default());
        assert!(rows_past((&cut_short, 0), 10, &[]).is_empty(), "a row cut short does not read whole");
    }
}
