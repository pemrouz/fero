//! A whole resource's place in its group's log (spec/LOG.md, "A whole
//! resource's place", PL2): a log reader's start and end, a whole link's
//! return, and a row read from a whole's place, at each entry and each
//! count of its records, against a plain list of what each entry holds:
//! in the ring, below it, past a cut and past the fold, with Raft's empty
//! entries and a batch of system records between.

use flow::Dials;
use wire::code::END as ENDED;
use wire::cursor::Place;
use wire::flow::{At, Start, Until, EXPIRED, RETRY};

use super::log::{check, drain, reader_from, serve};
use super::*;

/// The rows, beside `log.rs`'s in tests/plants.rs.
pub const ROWS: Table = &[
    ("a_whole_reads_from_each_entry", a_whole_reads_from_each_entry),
    ("a_whole_ends_at_each_entry", a_whole_ends_at_each_entry),
    ("a_wholes_now_holds_what_its_reader_saw", a_wholes_now_holds_what_its_reader_saw),
    ("a_whole_past_a_cut_is_told_its_last_entry", a_whole_past_a_cut_is_told_its_last_entry),
    ("a_whole_link_returns_at_each_entry", a_whole_link_returns_at_each_entry),
    ("a_row_reads_from_each_entry_of_the_whole", a_row_reads_from_each_entry_of_the_whole),
];

/// What each entry holds, from index 1: its records' partitions, `u1` or
/// `u2`, in order, `o` an outcome of `u1`; none for Raft's own, and `s` a
/// batch of system records alone.
const LOG: [&str; 12] = ["1", "212", "", "s", "2", "11", "", "o2", "2", "121", "", "2"];
/// The last entry's index.
const LAST_ENTRY: u64 = 12;

type Entries = Vec<(u64, Vec<u8>)>;

/// The whole of a resource, and its row `u1`.
const ROOT: (&[&str], &[&str]) = (&[], &[]);

/// Each entry's records by index, as their slots and sequences.
fn records() -> Vec<(u64, Vec<(u16, u64)>)> {
    let mut seqs: BTreeMap<u16, u64> = BTreeMap::new();
    let mut next = |c: char| {
        let s = slot(if c == '2' { "u2" } else { "u1" });
        let q = seqs.entry(s).or_default();
        *q += 1;
        (s, *q)
    };
    (1..).zip(LOG).map(|(i, e)| (i, e.chars().filter(|&c| c != 's').map(&mut next).collect())).collect()
}

/// The log applied to links whose ring holds the batches from index
/// `from` on.
fn served(from: u64) -> (Links, Entries) {
    let bytes: Entries = records()
        .iter()
        .zip(LOG)
        .map(|((i, recs), e)| {
            let recs: Vec<Vec<u8>> = recs
                .iter()
                .zip(e.chars())
                .map(|(&(_, q), c)| match c {
                    'o' => outcome(q, "u1"),
                    '2' => rec(q, "u2", 0),
                    _ => rec(q, "u1", 0),
                })
                .collect();
            let b = match e {
                "" => Vec::new(),
                "s" => system_batch(),
                _ => batch(&recs, T + i),
            };
            (*i, b)
        })
        .collect();
    let kept = |e: &&(u64, Vec<u8>)| e.0 >= from && !records()[wire::num::ix64(e.0 - 1)].1.is_empty();
    let ring_cap = bytes.iter().filter(kept).map(|e| held(&e.1)).sum();
    let mut l = links_with(Dials { ring_cap, ..Dials::default() });
    load(&mut l, &[(slot("u1"), 0), (slot("u2"), 0)]);
    for (i, b) in &bytes {
        apply_at(&mut l, b, *i);
    }
    (l, bytes)
}

/// The rings a row runs on: every batch, the last four, the last alone.
const RINGS: [u64; 3] = [1, 8, 12];

/// Each place in the log: the start, and each entry, whole or read up to
/// each of its records but the last.
fn places() -> Vec<Place> {
    let each =
        |(i, recs): (u64, Vec<_>)| (0..wire::num::len64(&recs).max(1)).map(move |count| Place { count, ..entry(i) });
    core::iter::once(entry(0)).chain(records().into_iter().flat_map(each)).collect()
}

/// The index of the first entry a reader at `p` has not had whole.
fn next(p: Place) -> u64 {
    p.at.seq() + u64::from(p.count == 0)
}

/// The runs a whole is owed from the entry at `from` up to `to`, as the
/// index and the sequences of each.
fn owed(from: u64, to: u64) -> Vec<(u64, Vec<u64>)> {
    let recs = records().into_iter().filter(|(i, r)| (from..=to).contains(i) && !r.is_empty());
    recs.map(|(i, r)| (i, r.into_iter().map(|r| r.1).collect())).collect()
}

/// What a subscription on L1 got: its `SNAP`s' entries, its runs with
/// their entries' indexes, and its `END`.
#[derive(Debug, PartialEq, Eq)]
struct Had {
    snaps: Vec<Option<u64>>,
    runs: Vec<(u64, Vec<u64>)>,
    end: Option<(u8, Option<u64>)>,
}

fn had(msgs: &[Msg]) -> Had {
    let mut h = Had { snaps: Vec::new(), runs: Vec::new(), end: None };
    for m in msgs {
        match m {
            Msg::Snap { at, .. } => h.snaps.push(*at),
            Msg::Delta { runs, at, .. } => h.runs.extend(at.iter().copied().zip(runs.iter().map(|r| r.1.clone()))),
            Msg::End { code, at, .. } => h.end = Some((*code, *at)),
        }
    }
    h
}

/// A whole reader from each place gets every entry past it, whole, each
/// with its index, once and in order, after one `SNAP` at now; past the
/// fold it ends `retry` (`subscribe.2`). Red with an index one off either
/// way, or an entry read in part taken as had.
fn a_whole_reads_from_each_entry() -> Result<(), String> {
    for ring in RINGS {
        for p in places() {
            let (mut l, log) = served(ring);
            let fx = reader_from(&mut l, 1, ROOT, Start::Place, Until::Never, At::Entry(p));
            let got = had(&serve(&mut l, &fx, &log, &[], 2)?);
            let want = Had { snaps: vec![Some(LAST_ENTRY)], runs: owed(next(p), LAST_ENTRY), end: None };
            same(&format!("from {p:?}, the ring from {ring}"), got, want)?;
        }
        let (mut l, _) = served(ring);
        reader_from(&mut l, 1, ROOT, Start::Place, Until::Never, At::Entry(entry(LAST_ENTRY + 1)));
        let want = Had { snaps: vec![], runs: vec![], end: Some((RETRY, None)) };
        same("past the fold", had(&drain(&mut l)?), want)?;
    }
    Ok(())
}

/// A whole reader ends before the first entry past its end, at once where
/// it has had all up to it: at each place, from the log's start and from
/// inside it, at now, and at an entry still to come, which it waits for
/// (`log-reader.5`). An entry read in part is past its place. Red with an
/// end one entry late or early.
fn a_whole_ends_at_each_entry() -> Result<(), String> {
    let ended = Some((ENDED, None));
    for ring in RINGS {
        for p in places() {
            for from in [0, 5].into_iter().filter(|&f| f < next(p)) {
                let (mut l, log) = served(ring);
                let end = Until::Place(At::Entry(p));
                let fx = reader_from(&mut l, 1, ROOT, Start::Place, end, At::Entry(entry(from)));
                let got = had(&serve(&mut l, &fx, &log, &[], 2)?);
                let want = Had { snaps: vec![Some(LAST_ENTRY)], runs: owed(from + 1, next(p) - 1), end: ended };
                same(&format!("from {from} to {p:?}, the ring from {ring}"), got, want)?;
                check(!l.has(L1, 1), "an ended reader is gone")?;
            }
        }
        // At now, and at the second entry after it.
        for (end, more) in [(At::Slots(&[][..]), 0), (At::Entry(entry(LAST_ENTRY + 2)), 2)] {
            let (mut l, log) = served(ring);
            let fx = reader_from(&mut l, 1, ROOT, Start::Earliest, Until::Place(end), At::Slots(&[]));
            let mut msgs = serve(&mut l, &fx, &log, &[], 2)?;
            let mut runs = owed(1, LAST_ENTRY);
            for i in 1..=3 {
                same("ended", had(&msgs).end.is_some(), i > more)?;
                apply_at(&mut l, &batch(&[rec(7 + i, "u2", 0)], T + LAST_ENTRY + i), LAST_ENTRY + i);
                msgs.extend(drain(&mut l)?);
                runs.extend((i <= more).then(|| (LAST_ENTRY + i, vec![7 + i])));
            }
            let got = had(&msgs);
            same(&format!("to {end:?}, the ring from {ring}"), (got.runs, got.end), (runs, ended))?;
        }
    }
    Ok(())
}

/// Slots a whole reader names as its start or its end are no place: it
/// starts or ends at now, which is no older than they say (LOG.md pick 9).
/// Behind them in any slot the fold ends it `retry` (`subscribe.5`), and
/// once it has them the reader is served. Red when the slots are read as a
/// place, or an end's are not held to the fold.
fn a_wholes_now_holds_what_its_reader_saw() -> Result<(), String> {
    let at = |one, two| [(slot("u1"), one), (slot("u2"), two)].map(|(s, q)| (s, Version::new(0, q).unwrap()));
    for ring in RINGS {
        // The fold's own, older, and one past it in either slot.
        for (one, two) in [(7, 7), (3, 1), (8, 7), (3, 8)] {
            let mut seen = at(one, two);
            seen.sort_unstable();
            let now = At::Slots(&seen[..]);
            for (start, end, from) in [
                (Start::Place, Until::Never, now),
                (Start::Earliest, Until::Place(now), At::Slots(&[][..])),
                (Start::Place, Until::Place(now), At::Entry(entry(5))),
            ] {
                let what = format!("seen {one} and {two}, {start:?} to {end:?}, the ring from {ring}");
                let (mut l, mut log) = served(ring);
                let first = match (start, from) {
                    (Start::Earliest, _) => 1,
                    (_, At::Entry(_)) => 6,
                    _ => LAST_ENTRY + 1,
                };
                let ended = (!matches!(end, Until::Never)).then_some((ENDED, None));
                let mut last = LAST_ENTRY;
                if one > 7 || two > 7 {
                    reader_from(&mut l, 1, ROOT, start, end, from);
                    same(&what, had(&drain(&mut l)?), Had { snaps: vec![], runs: vec![], end: Some((RETRY, None)) })?;
                    last += 1;
                    let b = batch(&[if one > 7 { rec(8, "u1", 0) } else { rec(8, "u2", 0) }], T + last);
                    apply_at(&mut l, &b, last);
                    log.push((last, b));
                }
                let fx = reader_from(&mut l, 1, ROOT, start, end, from);
                let got = had(&serve(&mut l, &fx, &log, &[], 2)?);
                let mut runs = owed(first, LAST_ENTRY);
                runs.extend((first <= LAST_ENTRY && last > LAST_ENTRY).then(|| (last, vec![8])));
                let snaps = if start == Start::Earliest { got.snaps.clone() } else { vec![Some(last)] };
                same(&what, got, Had { snaps, runs, end: ended })?;
            }
        }
    }
    Ok(())
}

/// The log cut below index 6: a whole reader whose next entry was cut and
/// is in no ring ends `expired`, told the last entry gone; one the ring
/// still serves, or at the cut or past it, reads on. Red when the cut's
/// slots decide it, or the entry told is one off.
fn a_whole_past_a_cut_is_told_its_last_entry() -> Result<(), String> {
    let cut = [(slot("u1"), 2), (slot("u2"), 3)];
    for ring in RINGS {
        for p in places() {
            let (mut l, log) = served(ring);
            let fx = reader_from(&mut l, 1, ROOT, Start::Place, Until::Never, At::Entry(p));
            let got = had(&serve(&mut l, &fx, &log[5..], &cut, 2)?);
            let want = if next(p) >= 6.min(ring) {
                (owed(next(p), LAST_ENTRY), None)
            } else {
                (vec![], Some((EXPIRED, Some(5))))
            };
            same(&format!("from {p:?} past the cut, the ring from {ring}"), (got.runs, got.end), want)?;
        }
    }
    Ok(())
}

/// A whole link that comes back at each entry goes on from it while the
/// ring holds the next, each run with its index; below it, it takes a
/// picture (`subscribe.3`); past the fold it ends `retry`. Red with a link
/// past the ring's first entry served from it: it would miss entries
/// without a word.
fn a_whole_link_returns_at_each_entry() -> Result<(), String> {
    for ring in RINGS {
        for index in 0..=LAST_ENTRY + 1 {
            let (mut l, _) = served(ring);
            let fx = sub(&mut l, L1, 1, Some(index));
            let at = format!("back at {index}, the ring from {ring}");
            let below = index + 1 < ring;
            same(&at, kinds(&fx), if below { vec!["picture"] } else { vec![] })?;
            let end = (index > LAST_ENTRY).then_some((RETRY, None));
            let runs = if below { vec![] } else { owed(index + 1, LAST_ENTRY) };
            same(&at, had(&drain(&mut l)?), Had { snaps: vec![], runs, end })?;
        }
    }
    Ok(())
}

/// A row read from a whole's place starts at the entry past it, and a
/// second `SNAP` tells the row's own place there: its slot's last record
/// the place has had, the records its count names among them (LOG.md
/// point 6). Below the row the feed starts at the whole value before it,
/// which may be one of those records. Past a cut that took records of the
/// row's slot it ends `expired`, for the place may lie before them, or
/// below the row the value. Red with the count dropped, a place one entry
/// off, or the value looked for below the place's entry alone.
fn a_row_reads_from_each_entry_of_the_whole() -> Result<(), String> {
    let u1 = slot("u1");
    // `u1`'s records, each with its entry and its place in it.
    let mine: Vec<(u64, u64, u64)> = records()
        .iter()
        .flat_map(|(i, r)| (0..).zip(r).filter(|(_, r)| r.0 == u1).map(|(n, r)| (*i, n, r.1)).collect::<Vec<_>>())
        .collect();
    for ring in RINGS {
        for (path, first) in [(&[][..], 1), (&["a"][..], 1), (&[][..], 6), (&["a"][..], 6)] {
            for p in places() {
                let (mut l, log) = served(ring);
                let from = At::Entry(p);
                let mut fx = reader_from(&mut l, 1, (&["u1"], path), Start::Place, Until::Never, from);
                if !path.is_empty() {
                    picture(&mut l, L1, 1, &[("u1", 7, 0)])?;
                    fx.list.retain(|e| !matches!(e, Effect::NeedPicture { .. }));
                }
                let cut = [(u1, 2), (slot("u2"), 3)];
                let cut = if first == 1 { &[][..] } else { &cut[..] };
                let msgs = serve(&mut l, &fx, &log[wire::num::ix64(first - 1)..], cut, 2)?;
                let at = format!("from {p:?}, lens {path:?}, the log from {first}, the ring from {ring}");
                let got = had(&msgs);
                let read = |&&(i, n, _): &&(u64, u64, u64)| i < next(p) || (i == next(p) && n < p.count);
                // Below the row, from the entry of its last whole value; 5
                // is an outcome.
                let whole = mine.iter().rev().filter(read).find(|r| r.2 != 5).map(|r| r.0);
                let start = if path.is_empty() { next(p) } else { whole.unwrap_or(1) };
                if start < first && (start < ring || !path.is_empty() && whole.is_none()) {
                    same(&at, got.end.map(|e| e.0), Some(EXPIRED))?;
                    continue;
                }
                let place = mine.iter().rev().find(read).map_or(0, |r| r.2);
                let told: Vec<Vec<(u16, u64)>> = msgs
                    .iter()
                    .filter_map(|m| if let Msg::Snap { place, .. } = m { place.clone() } else { None })
                    .collect();
                same(&at, told, vec![vec![(u1, 7)], vec![(u1, place)]])?;
                let want: Vec<u64> = mine.iter().filter(|r| r.0 >= start).map(|r| r.2).collect();
                let seqs: Vec<u64> = msgs
                    .iter()
                    .filter_map(|m| if let Msg::Delta { runs, .. } = m { Some(runs) } else { None })
                    .flat_map(|runs| runs.iter().flat_map(|r| r.1.clone()))
                    .collect();
                same(&at, seqs, want)?;
            }
        }
    }
    Ok(())
}
