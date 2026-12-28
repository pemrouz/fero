//! Boot's read of the retired folders (spec/SHELL.md 2.5): `journal.3`,
//! `.4`, `.5`, `.8`, `.16` and `.17`.
//!
//! In order: refuse what slice 1 cannot read (a `condemned-*` file, a file
//! whose kind or version boot cannot read, a segment of another dir); list
//! every `journal-<k>-<N>` by epoch and then N, spares and other names
//! passed over; end each folder at the next folder's first N less one, and
//! each segment where the next one's name says, trailing segments with no
//! first row passed over; read each segment's rows, each chain number one
//! more than the last, never past its end (`.4`), the newest folder's last
//! segment to where its chain stops (`.3`), where a look past the bad bytes
//! tells a torn end, cut (`.5`), from a row that cannot be read with whole
//! rows after it (SHELL 2.5); taint on a row that cannot be read (`.16`)
//! or a group whose log does not chain after its cut rows (`.8`); flush
//! each segment read through its read-only handle; and hand back the rows
//! as tape kind 6's pieces, the next chain number and each group's
//! offsets.

use std::collections::{BTreeMap, BTreeSet};
use std::io;

use kernel::{Row, RowBody};
use rule::rule;
use wire::file::{Header, HEADER};
use wire::journal::{self, kind, Row as WireRow, ROW_HEAD};
use wire::tape::Group;
use wire::Reader;

use crate::dir::{chain_of, Retired, RetiredFile};
use crate::journal::{Offsets, Start};
use crate::segment::HEAD;
use crate::Refused;

/// Tape kind 6's piece: every row from `first` to `last`, the last piece
/// marked `end`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Piece {
    /// Its first chain number.
    pub first: u64,
    /// Its last.
    pub last: u64,
    /// Whether it is the last piece.
    pub end: bool,
    /// The rows, in chain order.
    pub rows: Vec<Row>,
}

/// Rows boot read in one segment, for the journal reader: the folder (its
/// place in the retired list), the file, and the chain numbers read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    /// The folder's place in the list boot was given.
    pub folder: usize,
    /// The segment's name.
    pub name: String,
    /// The first chain number read there.
    pub first: u64,
    /// The last.
    pub last: u64,
}

/// What boot read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Booted {
    /// The rows, in kind 6's pieces; none for an empty journal.
    pub pieces: Vec<Piece>,
    /// Where the journal thread starts: the next chain number and each
    /// group's offsets.
    pub start: Start,
    /// Where the rows lie.
    pub spans: Vec<Span>,
}

/// Why boot refused the dir. Each has its SHAPES 11.7 name since V5-59
/// (SHELL 2.14): [`Refusal::named`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// A flush failed in an earlier life (`journal.12`), or a file is
    /// another dir's.
    Condemned(String),
    /// A file whose kind or version boot cannot read (`journal.17`): its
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
                "boot cannot read the dir as one dir, and its repair is not built yet: {why}"
            )),
            Refusal::Version(path) => {
                Refused::dir_version(format!("boot cannot read the kind or the version of the file {path}"))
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

/// Why boot did not give rows.
#[derive(Debug)]
pub enum Error {
    /// A refusal.
    Refused(Refusal),
    /// The disk's error.
    Disk(io::Error),
    /// A flush of a segment read failed: it is never tried again
    /// (`journal.12`), so the caller condemns the dir.
    Flush(io::Error),
}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Error::Disk(e)
    }
}

/// What a file's header reads as.
#[derive(Debug, PartialEq, Eq)]
enum Head {
    /// It does not read whole: torn, or no header.
    Torn,
    /// It reads, of the kind and version boot reads.
    Good(Header),
    /// It reads whole, but of another kind or version (`.17`).
    Other,
}

/// Reads a header strictly; one that reads whole with another kind or
/// version is [`Head::Other`] (`.17`; its off form takes it as good).
fn head_of(bytes: &[u8], kind: u8, version: u16) -> Head {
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

/// A file of a retired folder read whole, up to its limit.
pub(crate) fn read_whole(f: &Retired, file: &RetiredFile) -> io::Result<Vec<u8>> {
    let mut out = vec![0u8; usize::try_from(f.limit_of(file)).unwrap_or(usize::MAX)];
    let mut at = 0usize;
    while at < out.len() {
        let n = f.read_at(file, u64::try_from(at).unwrap_or(u64::MAX), out.get_mut(at..).unwrap_or_default())?;
        if n == 0 {
            break;
        }
        at += n;
    }
    out.truncate(at);
    Ok(out)
}

/// A wire row as Node's row.
pub(crate) fn node_row(r: &WireRow<'_>) -> Option<Row> {
    let body = match r.kind {
        kind::ENTRY => {
            let e = r.entry()?;
            RowBody::Entry { index: e.index, term: e.term, batch: e.batch.map(<[u8]>::to_vec).unwrap_or_default() }
        }
        kind::TERM_VOTE => {
            let f = |k: usize| r.body.get(k * 8..k * 8 + 8).and_then(|b| b.try_into().ok()).map(u64::from_le_bytes);
            RowBody::Hard { term: f(0)?, vote: f(1)?, commit: f(2)? }
        }
        kind::CUT => {
            let kept = r.body.get(8..16).and_then(|b| b.try_into().ok()).map(u64::from_le_bytes)?;
            RowBody::Cut { from: kept + 1 }
        }
        _ => return None,
    };
    Some(Row { chain: r.chain, group: r.group, body })
}

/// The group a row's head names, when its head reads: 40 bytes there and
/// a kind boot knows.
fn group_of_head(bytes: &[u8]) -> Option<Group> {
    let head = bytes.get(..usize::try_from(ROW_HEAD).unwrap_or(40))?;
    if !(kind::ENTRY..=kind::CUT).contains(head.first()?) {
        return None;
    }
    let resource: [u8; 16] = head.get(16..32)?.try_into().ok()?;
    let group = u16::from_le_bytes(head.get(32..34)?.try_into().ok()?);
    Some(Group { resource, group })
}

/// One segment as boot found it.
struct Found {
    folder: usize,
    name: String,
    n: u64,
    bytes: Vec<u8>,
    /// Its head reads with chain number `n`, and so does its first row.
    has_row: bool,
}

/// Rows read so far, and the rows that could not be read.
#[derive(Default)]
struct Read {
    rows: Vec<Row>,
    bad: Vec<(u64, Option<Group>)>,
    /// The groups of rows the look found past a bad row, by its chain
    /// number.
    past: Vec<(u64, ([u8; 16], u16))>,
    spans: Vec<Span>,
}

/// The least row's bytes: a cut row's head and body (SHAPES 6.3, 6.5).
const LEAST: u64 = ROW_HEAD as u64 + 16;

/// The look past a bad row at chain `bad` (SHELL 2.5): the groups of the
/// rows that read whole after it, in `rest` (its segment from the bad
/// row's first byte) and in the folder's `later` segments, from their
/// heads. A look only: no row it finds is read on. A row counts when its
/// chain number is above `bad` and no higher than rows of the least size
/// could reach in the bytes between; in a later segment, from its first
/// chain number. When the bad row's head reads, only its batch is torn, and
/// the look starts past its length: a user's value inside the batch may hold
/// a row's bytes. So it does past each row torn the same way that follows on
/// it, since that one starts where a row must. None found: a torn end.
fn rows_past(rest: &[u8], bad: u64, later: &[Found]) -> Vec<([u8; 16], u16)> {
    let mut groups = BTreeSet::new();
    let mut r = Reader::new(rest);
    let mut start = 1;
    for chain in bad.. {
        match r.journal_row() {
            Ok(row) if row.chain == chain && !whole(&row) => {
                start = rest.len() - usize::try_from(r.left()).unwrap_or(0);
            }
            _ => break,
        }
    }
    look(rest, start, (bad + 1, bad), &mut groups);
    for seg in later {
        let rows = seg.bytes.get(usize::try_from(HEAD).unwrap_or(45)..).unwrap_or_default();
        look(rows, 0, (seg.n, seg.n), &mut groups);
    }
    groups.into_iter().collect()
}

/// The rows of `bytes` that read whole from byte `start` on, each with a
/// chain number of at least `low` and at most `base` plus one for each
/// least row's bytes before it; each found is stepped past by its length.
fn look(bytes: &[u8], start: usize, (low, base): (u64, u64), groups: &mut BTreeSet<([u8; 16], u16)>) {
    let mut at = start;
    while let Some(skip) = bytes.get(at..).and_then(|b| b.iter().position(|k| (kind::ENTRY..=kind::CUT).contains(k))) {
        at += skip;
        let rest = bytes.get(at..).unwrap_or_default();
        let mut r = Reader::new(rest);
        let reach = base.saturating_add(u64::try_from(at).unwrap_or(u64::MAX) / LEAST);
        match r.journal_row() {
            Ok(row) if (low..=reach).contains(&row.chain) && whole(&row) => {
                groups.insert((row.group.resource, row.group.group));
                at += rest.len() - usize::try_from(r.left()).unwrap_or(0);
            }
            _ => at += 1,
        }
    }
}

/// Reads one segment's rows from chain `from`, to chain `ends` when the
/// segment has one, else to where its chain stops, with a look past that
/// place through the rest and the folder's `later` segments. Gives the
/// next chain.
fn read_segment(seg: &Found, from: u64, ends: Option<u64>, later: &[Found], read: &mut Read) -> u64 {
    let mut r = Reader::new(seg.bytes.get(usize::try_from(HEAD).unwrap_or(45)..).unwrap_or_default());
    let mut next = from;
    let end = rule!("journal.4", ends, off = None);
    while end.is_none_or(|e| next <= e) {
        let mut probe = r;
        match probe.journal_row() {
            Ok(row) if row.chain == next && whole(&row) => {
                if let Some(row) = node_row(&row) {
                    read.rows.push(row);
                }
                r = probe;
                next += 1;
            }
            Ok(_) | Err(_) => {
                if end.is_some() {
                    // `.16`: a row that cannot be read inside a segment that has an end.
                    read.bad.push((next, group_of_head(r.rest())));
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
                let past = rows_past(r.rest(), next, later);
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
    if next > from {
        read.spans.push(Span { folder: seg.folder, name: seg.name.clone(), first: from, last: next - 1 });
    }
    next
}

/// Whether a row boot or the reader read is whole: an entry's batch under
/// its own checksum too (SHAPES 6.3: every byte boot trusts sits under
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

/// Reads the retired folders, `retired` in epoch order, of the dir whose
/// member id is `member`, and gives the rows in pieces of at most `piece`
/// bytes of bodies. See the module's page.
///
/// # Errors
/// A [`Refusal`], or the disk's error.
pub fn boot(retired: &[Retired], member: [u8; 16], piece: u64) -> Result<Booted, Error> {
    // 1. What slice 1 cannot read, before any row.
    let mut folders: Vec<(usize, Vec<(u64, String)>)> = Vec::new();
    for (fi, f) in retired.iter().enumerate() {
        let mut segs = Vec::new();
        for name in f.names() {
            let path = f.path().join(&name).display().to_string();
            if name.starts_with("condemned-") {
                return Err(Error::Refused(Refusal::Condemned(format!("{path}: a flush failed in that life"))));
            }
            let is_boot = name == format!("boot-{}", f.epoch());
            let n = chain_of(&name, f.epoch());
            if !is_boot && n.is_none() {
                continue;
            }
            let file = f.open(&name)?;
            let mut head = vec![0u8; usize::try_from(HEADER).unwrap_or(36)];
            let got = f.read_at(&file, 0, &mut head)?;
            head.truncate(got);
            let (k, v) = if is_boot {
                (wire::boot::FILE_KIND, wire::boot::VERSION)
            } else {
                (journal::FILE_KIND, journal::VERSION)
            };
            match head_of(&head, k, v) {
                Head::Other => return Err(Error::Refused(Refusal::Version(path))),
                Head::Good(h) if !is_boot && h.member != member => {
                    return Err(Error::Refused(Refusal::Condemned(format!("{path}: a file of another dir"))));
                }
                _ => {}
            }
            if let Some(n) = n {
                segs.push((n, name));
            }
        }
        segs.sort_unstable();
        if !segs.is_empty() {
            folders.push((fi, segs));
        }
    }

    // 2. Each folder's segments, read whole, and the rows in chain order.
    let mut read = Read::default();
    let mut next: Option<u64> = None;
    let mut files: Vec<(usize, RetiredFile)> = Vec::new();
    for (bi, (fi, segs)) in folders.iter().enumerate() {
        let f = &retired[*fi];
        let folder_end = folders.get(bi + 1).and_then(|(_, s)| s.first()).map(|(n, _)| n.saturating_sub(1));
        let mut found = Vec::new();
        for (n, name) in segs {
            let file = f.open(name)?;
            let bytes = read_whole(f, &file)?;
            let mut r = Reader::new(&bytes);
            let head_ok = r.journal_segment().is_ok_and(|s| s.first == *n);
            let has_row = head_ok && r.journal_row().is_ok_and(|row| row.chain == *n);
            found.push(Found { folder: *fi, name: name.clone(), n: *n, bytes, has_row });
        }
        // A folder whose end is named past its first chain number held rows
        // an earlier boot read, so with no first row that reads it is damage
        // (`.16`), never empty.
        let named = folder_end.is_some_and(|e| found.first().is_some_and(|s| s.n <= e));
        let Some(last) = found.iter().rposition(|s| s.has_row).or(named.then_some(0)) else { continue };
        for (k, seg) in found.iter().enumerate().take(last + 1) {
            let end = if k < last { found.get(k + 1).map(|s| s.n.saturating_sub(1)) } else { folder_end };
            let from = seg.n;
            if let Some(c) = next.filter(|&c| c < from) {
                // Rows between are lost: a segment before stopped short.
                if !read.bad.iter().any(|b| b.0 == c) {
                    read.bad.push((c, None));
                }
            }
            let later = if k == last { found.get(last + 1..).unwrap_or_default() } else { &[] };
            let to = read_segment(seg, from, end, later, &mut read);
            next = Some(to);
            if to > from {
                files.push((*fi, f.open(&seg.name)?));
            }
        }
    }

    // 3. The group check (`.8`) and the taint (`.16`).
    let mut tainted: BTreeSet<([u8; 16], u16)> = BTreeSet::new();
    let check_cuts = rule!("journal.8", true, off = false);
    let mut last: BTreeMap<([u8; 16], u16), u64> = BTreeMap::new();
    for row in &read.rows {
        let key = (row.group.resource, row.group.group);
        let at = last.entry(key).or_insert(0);
        match &row.body {
            RowBody::Entry { index, .. } => {
                if *index != *at + 1 {
                    tainted.insert(key);
                }
                *at = *index;
            }
            RowBody::Cut { from } if check_cuts => {
                if *from > *at + 1 {
                    tainted.insert(key);
                }
                *at = from.saturating_sub(1);
            }
            _ => {}
        }
    }
    for &(chain, group) in &read.bad {
        if let Some(g) = group {
            tainted.insert((g.resource, g.group));
        }
        rule!("journal.16", {
            for row in read.rows.iter().filter(|r| r.chain > chain) {
                tainted.insert((row.group.resource, row.group.group));
            }
            for (_, g) in read.past.iter().filter(|(c, _)| *c == chain) {
                tainted.insert(*g);
            }
        });
    }
    if !tainted.is_empty() || !read.bad.is_empty() {
        let bad: Vec<String> = read.bad.iter().map(|(c, _)| c.to_string()).collect();
        let why = if bad.is_empty() {
            "a group's log does not chain after its cut rows".to_string()
        } else {
            format!("the journal's row at chain {} cannot be read", bad.join(", "))
        };
        return Err(Error::Refused(Refusal::Tainted { groups: tainted.into_iter().collect(), why }));
    }

    // 4. Each segment read flushed through its read-only handle, before a
    // row is handed out (2.5 step 3).
    for (fi, file) in &files {
        retired[*fi].flush(file).map_err(Error::Flush)?;
    }

    let mut offsets = Offsets::default();
    for row in &read.rows {
        offsets.see(row);
    }
    let next = read.rows.last().map_or(1, |r| r.chain + 1);
    Ok(Booted { pieces: pieces(read.rows, piece), start: Start { next, offsets }, spans: read.spans })
}

/// Rows in kind 6's pieces: at most `cap` bytes of bodies a piece, one row
/// at least, the last marked.
#[must_use]
pub fn pieces(rows: Vec<Row>, cap: u64) -> Vec<Piece> {
    let mut out: Vec<Piece> = Vec::new();
    let mut bytes = 0u64;
    for row in rows {
        let len = row.bytes() - u64::from(ROW_HEAD);
        match out.last_mut() {
            Some(p) if bytes + len <= cap => {
                p.last = row.chain;
                p.rows.push(row);
                bytes += len;
            }
            _ => {
                bytes = len;
                out.push(Piece { first: row.chain, last: row.chain, end: false, rows: vec![row] });
            }
        }
    }
    if let Some(p) = out.last_mut() {
        p.end = true;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const G: Group = Group { resource: [2; 16], group: 1 };

    /// A hard-state row of chain `chain`, 64 bytes.
    fn hard(chain: u64) -> Vec<u8> {
        let mut out = Vec::new();
        let body = [0u8; 24];
        journal::put_row(&mut out, &WireRow { kind: kind::TERM_VOTE, chain, group: G, body: &body });
        out
    }

    #[test]
    fn the_look_finds_a_whole_row_only_within_reach() {
        // A row at byte 112 past a bad row at chain 10 can be at most two
        // least rows on: chain 12.
        let mut bytes = vec![0u8; 112];
        bytes.extend(hard(12));
        assert_eq!(rows_past(&bytes, 10, &[]), vec![(G.resource, G.group)]);
        let mut far = vec![0u8; 112];
        far.extend(hard(13));
        assert!(rows_past(&far, 10, &[]).is_empty(), "a chain number past reach is not a row after it");
        let mut low = vec![0u8; 112];
        low.extend(hard(10));
        assert!(rows_past(&low, 10, &[]).is_empty(), "a row of the bad chain number or below is not after it");
        let torn = hard(11);
        let mut cut_short = vec![0u8; 56];
        cut_short.extend(torn.get(..50).unwrap_or_default());
        assert!(rows_past(&cut_short, 10, &[]).is_empty(), "a row cut short does not read whole");
    }

    /// SHELL 2.5: rows whose bodies fill a piece's cap exactly go in one
    /// piece.
    #[test]
    fn pieces_fill_to_their_cap() {
        // Bodies of 1,000 bytes: the entry's 17 and a batch of 983.
        let row = |chain| Row { chain, group: G, body: RowBody::Entry { index: chain, term: 1, batch: vec![7; 983] } };
        let four = pieces((1..=4).map(row).collect(), 4000);
        assert_eq!(four.iter().map(|p| (p.first, p.last, p.end)).collect::<Vec<_>>(), [(1, 4, true)]);
        let five = pieces((1..=5).map(row).collect(), 4000);
        assert_eq!(five.iter().map(|p| (p.first, p.last, p.end)).collect::<Vec<_>>(), [(1, 4, false), (5, 5, true)]);
    }
}
