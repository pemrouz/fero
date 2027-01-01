//! What is known of a group at one of its lines, by who read them so far: a
//! follower, as its rows come (spec/DISK.md 2.13), and a take, which goes on
//! from its follower's line, or from its saved rows' (2.3).

use kernel::{Row, RowBody};
use wire::start::Range;
use wire::tape::Group;

use crate::lease::Error;
use crate::offsets::Kept;
use crate::ranges::{after, chained, Place, Reach};
use crate::saves::SavedRows;

/// What the lines of a group up to one say, as far as a take needs it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seen {
    pub(crate) group: Group,
    /// The line: the last read, or the one its saved rows stand at; `None`
    /// before the first.
    pub(crate) place: Option<Place>,
    /// How far its follower read the log that line is in: no line of the group
    /// is there past its own.
    pub(crate) reach: Option<Reach>,
    /// The last entry, and the one its saved rows stand at.
    index: (u64, u64),
    /// The highest term with its vote, and the highest commit.
    pub(crate) hard: ((u64, u64), u64),
    pub(crate) kept: Kept,
}

impl Seen {
    /// What its saved rows say of `group`, or, with none, nothing yet.
    pub(crate) fn of(group: Group, saved: Option<&SavedRows>) -> Seen {
        let index = saved.map_or(0, |s| s.file.index);
        Seen {
            group,
            place: saved.map(SavedRows::place),
            reach: None,
            index: (index, index),
            hard: ((0, 0), 0),
            kept: saved.map_or_else(Kept::default, |s| Kept::of(s.file.index, s.offset)),
        }
    }

    /// Whether it knows the rows that its group's log begins after, `base`
    /// ([`crate::hold::Log::base`]), or later ones: no line says that they
    /// came.
    pub(crate) fn has(&self, base: Option<&SavedRows>) -> bool {
        base.is_none_or(|b| b.file.index <= self.index.1)
    }

    /// Of the group's `lines`, those not read yet; `None` when they do not name
    /// its line, or begin after rows it lacks, `base`.
    pub(crate) fn rest(&self, lines: &[Range], base: Option<&SavedRows>) -> Option<Vec<Range>> {
        if !self.has(base) {
            return None;
        }
        let mut rest = after(lines, self.place?)?;
        if let (Some(r), Some(reach)) = (rest.first_mut(), self.reach) {
            if r.word == reach.word {
                r.lo = reach.next.clamp(r.lo, r.hi.saturating_add(1).max(r.lo));
            }
        }
        Some(rest)
    }

    /// Takes in `rows`, the next of the group, the last of them line `last`.
    ///
    /// # Errors
    /// The refusal of rows that do not chain: then it stands where it did.
    pub(crate) fn reads(&mut self, rows: &[Row], last: Option<Place>) -> Result<(), Error> {
        self.index.0 = chained((self.group.resource, self.group.group), self.index, rows)?;
        self.place = last.or(self.place);
        for row in rows {
            self.kept.see(&row.body);
            if let RowBody::Hard { term, vote, commit } = row.body {
                self.hard = (self.hard.0.max((term, vote)), self.hard.1.max(commit));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wire::rows::Conf;

    const G: Group = Group { resource: [1; 16], group: 0 };

    /// What a follower knows at a line, and then a take of the lines after
    /// it, is what one read of all of them knows.
    #[test]
    fn a_read_in_parts_knows_what_one_read_knows() {
        let entry = |index: u64, records: u32| {
            let mut batch = vec![0u8; 55];
            batch[30..38].copy_from_slice(&(index * 10).to_le_bytes());
            batch[47..51].copy_from_slice(&records.to_le_bytes());
            RowBody::Entry { index, term: 1, batch: if records == 0 { Vec::new() } else { batch } }
        };
        let hard = |term, vote, commit| RowBody::Hard { term, vote, commit };
        let bodies = [
            hard(1, 7, 0),
            entry(1, 0),
            entry(2, 3),
            hard(1, 7, 1),
            entry(3, 2),
            RowBody::Member { index: 4, term: 1, change: Conf::Leave },
            hard(2, 9, 2),
            RowBody::Cut { from: 3 },
            entry(3, 1),
            hard(2, 9, 3),
            entry(4, 0),
        ];
        let rows: Vec<Row> = (1..).zip(bodies).map(|(chain, body)| Row { chain, group: G, body }).collect();
        let line = |rows: &[Row]| rows.last().map(|r| (5, r.chain));
        let mut whole = Seen::of(G, None);
        whole.reads(&rows, line(&rows)).unwrap();
        assert_eq!((whole.place, whole.index, whole.hard), (Some((5, 11)), (4, 0), ((2, 9), 3)));
        for k in 0..=rows.len() {
            let (first, rest) = rows.split_at(k);
            let mut parts = Seen::of(G, None);
            parts.reads(first, line(first)).unwrap();
            parts.reads(rest, line(rest)).unwrap();
            assert_eq!(parts, whole, "in parts at {k}");
        }
    }

    /// The lines left to read start past the last one of the group's, or as
    /// far as that start's log was read; another start's lines are all left.
    #[test]
    fn what_is_left_to_read_starts_where_the_log_was_read_to() {
        let range = |word, lo, hi| Range { word, lo, hi };
        let lines = [range(5, 1, 20), range(6, 3, 9), range(5, 40, u64::MAX)];
        let rest = |place, next| {
            let reach = Some(Reach { word: 5, next, first: 1, at: 99 });
            Seen { place: Some(place), reach, ..Seen::of(G, None) }.rest(&lines, None)
        };
        assert_eq!(rest((5, 4), 12), Some(vec![range(5, 12, 20), lines[1], lines[2]]));
        assert_eq!(rest((5, 4), 50), Some(vec![range(5, 21, 20), lines[1], lines[2]]), "not past its range");
        assert_eq!(rest((6, 4), 50), Some(vec![range(6, 5, 9), lines[2]]), "not of another start");
        assert_eq!(rest((5, 41), 50), Some(vec![range(5, 50, u64::MAX)]));
        assert_eq!(rest((5, 30), 50), None, "a line in none of them");
    }
}
