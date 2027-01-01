//! The lines of the root's log a group stands on, read by the ranges its
//! `start` names (spec/DISK.md 2.3, 2.4): `dir-lease.17`, `journal.4`, `.8`
//! and `.16`.

use std::path::Path;

use kernel::{Row, RowBody};
use rule::rule;
use wire::start::{Range, Start};

use crate::dir::{chain_of, segments};
use crate::disk::{found, read_pieces, shown, Disk, Handle};
use crate::lease::Error;
use crate::read::{head_of, read_segment, Found, Head, Read, Refusal};
use crate::root::word_name;
use crate::Refused;

/// A line of the root's log: its server start's word, and its chain number.
pub(crate) type Place = (u64, u64);

/// How far a start's log was read: each line of start `word` below `next`,
/// which begins at byte `at` of the file whose first line is `first`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Reach {
    pub(crate) word: u64,
    pub(crate) next: u64,
    pub(crate) first: u64,
    pub(crate) at: u64,
}

/// Why a read gave no rows.
#[derive(Debug)]
pub(crate) enum Lack {
    /// A file the table stands on is not on the disk: its path, that of a
    /// file a `start` names or of the `start` itself.
    Missing(String),
    /// What stops the take.
    Stop(Error),
}

impl Lack {
    pub(crate) fn missing(path: &Path) -> Lack {
        Lack::Missing(shown(path).display().to_string())
    }
}

impl<E: Into<Error>> From<E> for Lack {
    fn from(e: E) -> Lack {
        Lack::Stop(e.into())
    }
}

/// Of a group's `lines`, in the order read, those after line `chain` of
/// start `word`: the rest of the lines it is in, and all that come after
/// them. `None` when it is in none. For a save's mark all are then read, and
/// the kernel passes over what the rows hold.
pub(crate) fn after(lines: &[Range], (word, chain): Place) -> Option<Vec<Range>> {
    let k = lines.iter().position(|r| within(r, (word, chain)))?;
    let first = Range { lo: chain + 1, ..lines[k] };
    Some([first].into_iter().chain(lines[k + 1..].iter().copied()).collect())
}

/// Whether a line is one of `r`'s, or the one before its first, which is the
/// mark of saved rows that came from another server before the group had a line
/// of its own here (spec/DISK.md 2.15).
pub(crate) fn within(r: &Range, (word, chain): Place) -> bool {
    r.word == word && (r.lo.saturating_sub(1)..=r.hi).contains(&chain)
}

/// The ranges `s` names, then its holder's own lines from where they
/// begin to `upto` (its let-go line) or to where its chain stops (`.17`).
/// Off, each range from its start's first line.
pub(crate) fn ranges_of(s: &Start, upto: Option<u64>) -> Vec<Range> {
    let mut ranges = s.ranges.clone();
    ranges.push(Range { word: s.word, lo: s.own_from, hi: upto.unwrap_or(u64::MAX) });
    rule!("dir-lease.17", ranges, off = whole_of(&ranges))
}

/// `.17`'s off form: each range read from its start's first line on.
#[cfg_attr(not(feature = "switch"), allow(dead_code))]
fn whole_of(ranges: &[Range]) -> Vec<Range> {
    ranges.iter().map(|r| Range { lo: 1, ..*r }).collect()
}

/// What one range gave: the table's rows in it, each group's apart, and
/// the last chain number read.
#[derive(Debug, Default)]
struct Got {
    rows: [Vec<Row>; 2],
    last: u64,
}

/// The first row a range's read could not read: its chain number, the
/// group its head names, its segment, and the groups the look found past
/// it.
type BadRow = (u64, Option<wire::tape::Group>, usize, Vec<([u8; 16], u16)>);

/// Each range read once for both groups, and the files read. A group takes
/// its own rows out, so no row is copied. The two may read one range from
/// other lines on (`wants`): it is read from the first. One that goes on where
/// a log was read to (`reach`) is read from that byte.
#[derive(Default)]
pub(crate) struct Reads {
    wants: Vec<Range>,
    pub(crate) reach: Vec<Reach>,
    done: Vec<(Range, Got)>,
    pub(crate) files: Vec<Handle>,
}

impl Reads {
    /// Reads that will ask each range of `wants`.
    pub(crate) fn of(wants: Vec<Range>) -> Reads {
        Reads { wants, ..Reads::default() }
    }

    /// Group `g`'s rows of resource `id` in range `r` (an open one's `hi`
    /// is `u64::MAX`), and the last chain number read; each range read
    /// once.
    pub(crate) fn read(
        &mut self,
        (d, log, member): (&dyn Disk, &Path, [u8; 16]),
        r: &Range,
        id: [u8; 16],
        g: u16,
    ) -> Result<(Vec<Row>, u64), Lack> {
        let ends = |d: &Range| (d.word, d.hi) == (r.word, r.hi);
        let k = match self.done.iter().position(|(d, _)| ends(d) && d.lo <= r.lo) {
            Some(k) => k,
            None => {
                let lo = self.wants.iter().filter(|w| ends(w)).map(|w| w.lo).fold(r.lo, u64::min);
                let r = &Range { lo, ..*r };
                let from = self.reach.iter().find(|at| (at.word, at.next) == (r.word, r.lo)).copied();
                let read = read_range(d, log, member, (r, from), id, &mut self.files);
                let read = read.map_err(|e| unread_log(r.word, e))?;
                self.done.push((*r, read));
                self.done.len() - 1
            }
        };
        let got = &mut self.done[k].1;
        let mut rows = std::mem::take(&mut got.rows[usize::from(g.min(1))]);
        rows.retain(|row| row.chain >= r.lo);
        Ok((rows, got.last.max(r.lo.saturating_sub(1))))
    }
}

/// What a take stops with as a file of start `word`'s log does not read: it
/// breaks the table that stands on it, and no other (DISK 2.3).
pub(crate) fn unread_log(word: u64, e: Lack) -> Lack {
    match e {
        Lack::Stop(Error::Disk(e)) => {
            let why = format!("the log of the server start {} does not read: {e}", word_name(word));
            Lack::Stop(Refused::journal_unreadable(why).into())
        }
        e => e,
    }
}

/// The rows of resource `id`, both groups', among start `r.word`'s lines
/// from chain `r.lo`, at `from` where that is known, to `r.hi`, read as SHELL
/// 2.5 says:
/// each segment's end from the next one's name; an open range's trailing
/// segments with no row passed over, and the last one read to where its
/// chain stops, its torn end cut. Each file read kept in `files`. A range
/// with no file, whose first line is below its first file, or whose rows
/// stop short in a file with nothing after them, is [`Lack::Missing`].
fn read_range(
    d: &dyn Disk,
    log: &Path,
    member: [u8; 16],
    (r, from): (&Range, Option<Reach>),
    id: [u8; 16],
    files: &mut Vec<Handle>,
) -> Result<Got, Lack> {
    if r.hi < r.lo {
        // A holder let go with no line of its own: nothing to read.
        return Ok(Got { rows: [Vec::new(), Vec::new()], last: r.hi });
    }
    let open = r.hi == u64::MAX;
    let names = segments(d, log, r.word)?;
    let segs: Vec<(u64, &String)> = names.iter().filter_map(|n| Some((chain_of(n, r.word)?, n))).collect();
    let missing = |c: u64| Err(Lack::missing(&log.join(format!("{}-{c}", word_name(r.word)))));
    let Some(k0) = segs.iter().rposition(|(n, _)| *n <= r.lo) else { return missing(r.lo) };
    // A closed range's rows end at `hi`, so its files are read to their
    // first piece of zeros, where a file made ahead has its last row; one
    // whose rows do not read so (a value may hold as many zeros) is read
    // whole.
    let read = |(n, name): (u64, &String), files: &mut Vec<Handle>, short| -> Result<Found, Lack> {
        let path = log.join(name);
        let Some(h) = found(d.open_read(&path))? else { return Err(Lack::missing(&path)) };
        let from = from.filter(|at| at.first == n);
        let (n, at) = from.map_or((n, 0), |from| (from.next, from.at));
        let room = usize::try_from(crate::journal::Dials::SHELL.segment.saturating_sub(at)).unwrap_or(0);
        let bytes = |short| {
            read_pieces(d, &h, at, room, short).map(|(bytes, blank)| Found { n, rest: from.is_some(), bytes, blank })
        };
        let mut f = bytes(short)?;
        if short && !f.has_row() {
            f = bytes(false)?;
        }
        let mut head = vec![0; usize::try_from(wire::file::HEADER).unwrap_or(36)];
        let n = d.read_at(&h, 0, &mut head)?;
        files.push(h);
        match head_of(&head[..n], wire::journal::FILE_KIND, wire::journal::VERSION) {
            Head::Other => return Err(Refusal::Version(path.display().to_string()).named().into()),
            Head::Good(h) if h.member != member => {
                let why = format!("{}: a file of another dir", path.display());
                return Err(Refusal::Condemned(why).named().into());
            }
            _ => {}
        }
        Ok(f)
    };
    // Past `hi`, a hung holder's late files: no row of them counts
    // (`journal.4`). Off, they are read.
    let past = rule!("journal.4", r.hi, off = u64::MAX);
    let mut segs_read = Vec::new();
    for &seg in segs.iter().skip(k0).take_while(|(n, _)| *n <= past) {
        segs_read.push(read(seg, files, !open)?);
    }
    // An open range's trailing segments with no first row are passed over
    // when no whole row is in them: a cut can leave a named empty one after
    // a torn one. A closed range has a row in each.
    let last = if open { segs_read.iter().rposition(Found::has_row).unwrap_or(0) } else { segs_read.len() - 1 };
    let mut got = Got { rows: [Vec::new(), Vec::new()], last: r.lo.saturating_sub(1) };
    let ours = |row: &wire::journal::Row<'_>| row.chain >= r.lo && row.group.resource == id && row.group.group < 2;
    // The first row that cannot be read, its file and the groups the look
    // found past it; the read goes on from the next segment, so the
    // groups with a row after it are known.
    let mut bad: Option<BadRow> = None;
    for (k, seg) in segs_read.iter().enumerate().take(last + 1) {
        let ends = match segs_read.get(k + 1) {
            Some(next) if k < last => Some(next.n.saturating_sub(1).min(r.hi)),
            _ if open => None,
            _ => Some(r.hi),
        };
        let later = if k == last { segs_read.get(last + 1..).unwrap_or_default() } else { &[] };
        let mut one = Read::default();
        let mut to = read_segment(seg, ends, later, ours, &mut one);
        let short = |to| ends.is_some_and(|e| to <= e);
        if (!one.bad.is_empty() || short(to)) && (!open || ends.is_none()) {
            // A holder not proven gone may be writing as the file is read:
            // a bad row with whole rows after it in an open range is read
            // again once before it is judged (DISK 2.3 step 2).
            let again = read(segs[k0 + k], files, false)?;
            one = Read::default();
            to = read_segment(&again, ends, later, ours, &mut one);
        }
        match one.bad.first() {
            Some(&(chain, g)) if bad.is_none() => {
                bad = Some((chain, g, k, one.past.iter().map(|(_, g)| *g).collect()));
            }
            None if short(to) => return missing(to),
            _ => {}
        }
        for row in one.rows {
            got.rows[usize::from(row.group.group)].push(row);
        }
        got.last = got.last.max(to.saturating_sub(1));
    }
    if let Some((chain, g, k, past)) = bad {
        // Judged for this table's groups (DISK 2.3 step 2): its own group
        // when its head reads, and, by `journal.16`, every group with a
        // row after it. Off, only its own is named. A head that names
        // another table is under no checksum that held, so the take
        // refuses whatever it names.
        let mut groups: Vec<([u8; 16], u16)> = g.map(|g| (g.resource, g.group)).into_iter().collect();
        rule!("journal.16", {
            let after = got.rows.iter().flatten().filter(|row| row.chain > chain);
            groups.extend(after.map(|row| (row.group.resource, row.group.group)).chain(past));
        });
        groups.retain(|(res, _)| *res == id);
        groups.sort_unstable();
        groups.dedup();
        let why = format!("the row at chain {chain} of {} cannot be read", log.join(segs[k0 + k].1).display());
        return Err(Refusal::Tainted { groups, why }.named().into());
    }
    Ok(got)
}

/// The group check (`journal.8`): group `g`'s entries in `rows` follow each
/// other from the one after `at`, the last entry before them, each cut no
/// higher than one past the last entry, as the rows replay the log; else the
/// group is tainted. The last entry after them. `saved` is the index the
/// group's saved rows stand at, 0 for none: the rows after those may
/// begin past that entry, where a later cut drops them (spec/HEAL.md 2.10).
/// Off, the cuts are not checked.
pub(crate) fn chained((id, g): ([u8; 16], u16), (mut at, saved): (u64, u64), rows: &[Row]) -> Result<u64, Error> {
    let check_cuts = rule!("journal.8", true, off = false);
    let tainted = |chain: u64| -> Result<u64, Error> {
        let why = format!("group {g}'s log does not chain at chain {chain}");
        Err(Refusal::Tainted { groups: vec![(id, g)], why }.named().into())
    };
    // The chain number of the first entry past a gap.
    let mut gap = None;
    for row in rows {
        match &row.body {
            RowBody::Entry { index, .. } | RowBody::Member { index, .. } if *index > saved && gap.is_none() => {
                match *index == at + 1 {
                    true => at = *index,
                    false if saved != 0 && at == saved && *index > at => gap = Some(row.chain),
                    false => return tainted(row.chain),
                }
            }
            RowBody::Cut { from } if gap.is_some() => gap = gap.filter(|_| *from > at + 1),
            RowBody::Cut { from } if check_cuts => match *from > at + 1 {
                true => return tainted(row.chain),
                false => at = from.saturating_sub(1).max(saved),
            },
            _ => {}
        }
    }
    gap.map_or(Ok(at), tainted)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Saved rows at entry 6, and after their mark a cut from 5, which a new
    /// leader made below them: the log chains.
    #[test]
    fn a_cut_below_the_saved_rows_index_chains() {
        let group = wire::tape::Group { resource: [1; 16], group: 0 };
        let entry = |index| RowBody::Entry { index, term: 2, batch: Vec::new() };
        let bodies = [RowBody::Cut { from: 5 }, entry(5), entry(6), entry(7)];
        let rows: Vec<Row> = (10..).zip(bodies).map(|(chain, body)| Row { chain, group, body }).collect();
        assert!(chained((group.resource, 0), (6, 6), &rows).is_ok_and(|at| at == 7));
    }
}
