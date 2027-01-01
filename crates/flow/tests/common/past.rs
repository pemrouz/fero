//! P2 (spec/PAST.md): a past's log read, against a plain model of the log.

use alloc::collections::BTreeMap;

use flow::{Dials, Effects, Input, Links};
use wire::change::Step;
use wire::flow::{put_log_read, At, Places, Start, Until, EXPIRED, SUB_PAST};
use wire::num::ix64;
use wire::value::{put_value, Value};
use wire::Version;

use super::log::{check, gone_in, logged, rec_in, serve};
use super::rows::{seqs_of, Seeds};
use super::{apply_at, batch, body, int, links_with, load, slot, step, twin, Msg, Table, G, L1, RES, T};

pub const ROWS: Table = &[
    ("a_past_begins_at_its_whole_value_and_ends_at_its_start", a_past_begins_at_its_whole_value_and_ends_at_its_start),
    ("seeded_pasts_fold_to_the_row_or_room_as_it_was", seeded_pasts_fold_to_the_row_or_room_as_it_was),
];

/// A past's `SUB` on link L1, as [`super::log::reader_from`].
fn past_from(
    l: &mut Links,
    lens: (&[&str], &[&str]),
    start: Start,
    end: Until<At<Places<'_>>>,
    from: At<Places<'_>>,
) -> Effects {
    let rows: Vec<Step<'_>> = lens.0.iter().map(|k| Step::Text(k)).collect();
    let path: Vec<Step<'_>> = lens.1.iter().map(|k| Step::Text(k)).collect();
    let mut msg = Vec::new();
    put_log_read(&mut msg, 1, &RES, G.group, from, (&rows, &path), start, end).unwrap();
    msg[1] |= SUB_PAST;
    let s = wire::flow::sub(msg[1], body(&msg)).unwrap();
    step(l, Input::Sub { link: L1, group: G, sub: s })
}

/// What [`told`] gives.
type Told = (Vec<u64>, Vec<u64>, Option<u8>);

/// What a past's `SUB` was answered: its records of `u1`'s, each `SNAP`'s
/// place in `u1`'s slot, and its end.
fn told(msgs: &[Msg]) -> Result<Told, String> {
    let (mut places, mut end) = (Vec::new(), None);
    for m in msgs {
        match m {
            Msg::Snap { first, last, place, rows, .. } => {
                check(*first && *last && rows.is_empty(), "a SNAP of rows, or in parts")?;
                places.push(place.iter().flatten().find(|p| p.0 == slot("u1")).map_or(0, |p| p.1));
            }
            Msg::End { code, .. } => end = Some(*code),
            _ => {}
        }
    }
    Ok((seqs_of(msgs, 1), places, end))
}

fn v(q: u64) -> Version {
    Version::new(0, q).unwrap()
}

/// An object of one number.
fn one(k: &str, n: i64) -> Vec<u8> {
    let mut out = Vec::new();
    put_value(&mut out, &Value::Object(vec![(k.into(), Value::Int(i32::try_from(n).unwrap()))]));
    out
}

/// A row written whole at 1 and 5, in a field at 2, 3, 6 and 7, and removed
/// at 4. A past's feed begins at the last of the whole ones before a commit
/// its start names, or at or before a place, and ends where it starts, or
/// at its end, a version's after its commit. Red with a feed from the start,
/// one from a field's write, or one that goes on.
fn a_past_begins_at_its_whole_value_and_ends_at_its_start() -> Result<(), String> {
    let (a, u1) = (slot("u1"), &["u1"][..]);
    let recs = [
        rec_in(1, u1, &[], &one("a", 1)),
        rec_in(2, u1, &["b"], &int(2)),
        rec_in(3, u1, &["b"], &int(3)),
        gone_in(4, u1),
        rec_in(5, u1, &[], &one("a", 5)),
        rec_in(6, u1, &["b"], &int(6)),
        rec_in(7, u1, &["b"], &int(7)),
    ];
    let (never, now, p2, p6) = (Until::Never, At::Slots(&[][..]), [(a, v(2))], [(a, v(6))]);
    // A start, its cursor, its end, the sequences fed, and a found start's
    // place.
    type Case<'a> = (Start, At<Places<'a>>, Until<At<Places<'a>>>, core::ops::RangeInclusive<u64>, Option<u64>);
    let cases: [Case<'_>; 15] = [
        (Start::Version(v(7)), now, never, 5..=7, Some(6)),
        (Start::Version(v(5)), now, never, 4..=5, Some(4)),
        (Start::Version(v(4)), now, never, 1..=4, Some(3)),
        (Start::Version(v(1)), now, never, 1..=1, Some(0)),
        (Start::Version(v(3)), now, Until::Version(v(6)), 1..=6, Some(2)),
        (Start::Version(v(6)), now, Until::Version(v(2)), 5..=6, Some(5)),
        (Start::Back(1), now, never, 5..=6, Some(6)),
        (Start::Back(3), now, never, 4..=4, Some(4)),
        (Start::Back(9), now, Until::Place(now), 1..=7, Some(0)),
        (Start::Time(T + 3), now, never, 1..=3, Some(3)),
        (Start::Time(T + 90), now, never, 5..=7, Some(7)),
        (Start::Place, At::Slots(&p2), never, 1..=2, None),
        (Start::Place, At::Slots(&p2), Until::Place(At::Slots(&p6)), 1..=6, None),
        (Start::Place, now, never, 5..=7, None),
        (Start::Earliest, now, Until::Time(T + 2), 1..=2, Some(0)),
    ];
    for ring in [1 << 20, 1] {
        for (k, (start, from, end, fed, place)) in cases.clone().into_iter().enumerate() {
            let (mut l, log) = logged(ring, &["u1"], &recs);
            let fx = past_from(&mut l, (u1, &[]), start, end, from);
            let got = told(&serve(&mut l, &fx, &log, &[], 2)?)?;
            let places: Vec<u64> = [7].into_iter().chain(place).collect();
            let want = (fed.collect::<Vec<_>>(), places, Some(wire::code::END));
            check(got == want, &format!("case {k} ({start:?}), ring {ring}: {got:?}, want {want:?}"))?;
        }
    }
    Ok(())
}

/// What one record does to a row.
#[derive(Clone, Copy, Debug)]
enum Did {
    Set(i64),
    Field(i64),
    Gone,
}

/// A row's two fields, and a partition's rows by name.
type Rows = BTreeMap<&'static str, (i64, Option<i64>)>;

/// Writes `did` to `rows`.
fn fold(rows: &mut Rows, row: &'static str, did: Did) {
    match did {
        Did::Set(n) => _ = rows.insert(row, (n, None)),
        Did::Field(n) => _ = rows.entry(row).and_modify(|r| r.1 = Some(n)),
        Did::Gone => _ = rows.remove(row),
    }
}

/// One batch of the model: its slot's sequences, and `u1`'s records among
/// them.
struct Made {
    seqs: Vec<u64>,
    mine: Vec<(u64, &'static str, Did)>,
}

/// Over seeds, a log of `u1`'s rows, of its slot's twin and of another
/// slot's, plain or in groups: a past of a row, a room, a row of it or a
/// field, from each start to each end, below the ring and in it, past a cut
/// now and then. What is fed up to the start folds to the lens's value
/// there, every record of the partition from the start to the end follows,
/// and the past ends. Of one row of a room the row's do, with the last of
/// the room in each batch of them, and of the others only the one a version
/// names. `expired` comes only where the cut took what the lens's value
/// needs. Red with the walk stopped at a field's write, the last record at
/// the start taken for one before it, or a cut log read on.
fn seeded_pasts_fold_to_the_row_or_room_as_it_was() -> Result<(), String> {
    for seed in 1..=400u64 {
        seeded(&mut Seeds(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)).map_err(|e| format!("seed {seed}: {e}"))?;
    }
    Ok(())
}

fn seeded(r: &mut Seeds) -> Result<(), String> {
    let (a, other, grouped) = (slot("u1"), twin("u1"), r.below(2) == 0);
    let ring = [1, 300, 1 << 20][ix64(r.below(3))];
    let mut l = links_with(Dials { ring_cap: ring, ..Dials::default() });
    load(&mut l, &[(a, 0), (slot("u2"), 0)]);
    let (mut log, mut all) = (Vec::new(), Vec::new());
    let (mut seq, mut beside, mut now) = (0u64, 0u64, Rows::new());
    for i in 1..=8 + r.below(30) {
        let mut made = Made { seqs: Vec::new(), mine: Vec::new() };
        let mut recs = Vec::new();
        for _ in 0..=r.below(3) {
            let row = if r.below(2) == 0 { "r1" } else { "r2" };
            let key: &[&str] = if grouped { &["u1", row] } else { &["u1"] };
            let row = if grouped { row } else { "u1" };
            let n = i64::try_from(r.below(1000)).unwrap();
            let did = match r.below(12) {
                0..=3 => {
                    beside += 1;
                    recs.push(rec_in(beside, &["u2"], &[], &int(n)));
                    continue;
                }
                4 => {
                    seq += 1;
                    made.seqs.push(seq);
                    recs.push(rec_in(seq, &[&other], &[], &int(n)));
                    continue;
                }
                5..=9 if now.contains_key(row) => Did::Field(n),
                10 => Did::Gone,
                _ => Did::Set(n),
            };
            seq += 1;
            recs.push(match did {
                Did::Set(n) => rec_in(seq, key, &[], &one("a", n)),
                Did::Field(n) => rec_in(seq, key, &["b"], &int(n)),
                Did::Gone => gone_in(seq, key),
            });
            fold(&mut now, row, did);
            made.seqs.push(seq);
            made.mine.push((seq, row, did));
        }
        let b = batch(&recs, T + i);
        apply_at(&mut l, &b, i);
        log.push((i, b));
        all.push(made);
    }
    for _ in 0..12 {
        one_past(r, (&mut l, &log), &all, grouped)?;
    }
    Ok(())
}

/// One past of a seeded log, which ends.
fn one_past(r: &mut Seeds, l: (&mut Links, &[(u64, Vec<u8>)]), all: &[Made], grouped: bool) -> Result<(), String> {
    let a = slot("u1");
    let num = |n: usize| u64::try_from(n).unwrap();
    let pick = |r: &mut Seeds, n: usize| ix64(r.below(num(n.max(1))));
    // The slot's place after each batch, from none on.
    let mut after = vec![0u64];
    for m in all {
        after.push(m.seqs.last().copied().unwrap_or(after[after.len() - 1]));
    }
    let seen = after[after.len() - 1];
    let lens: (&[&str], &[&str]) = match (grouped, r.below(3)) {
        (true, 0) => (&["u1"], &[]),
        (true, 1) => (&["u1", "r1"], &[]),
        (true, _) => (&["u1", "r1"], &["b"]),
        (false, 0) => (&["u1"], &["b"]),
        (false, _) => (&["u1"], &[]),
    };
    let seen_by = |rows: &Rows| match lens {
        ([_], []) if grouped => format!("{rows:?}"),
        (rows_of, []) => format!("{:?}", rows.get(rows_of[rows_of.len() - 1])),
        (rows_of, _) => format!("{:?}", rows.get(rows_of[rows_of.len() - 1]).and_then(|x| x.1)),
    };
    let mine: Vec<(usize, u64)> =
        all.iter().enumerate().flat_map(|(i, m)| m.mine.iter().map(move |x| (i, x.0))).collect();
    let touched: Vec<usize> =
        (0..all.len()).filter(|&i| all[i].mine.iter().any(|x| lens.0.len() == 1 || x.1 == "r1")).collect();
    // A start, its cursor, and the count of batches before it.
    let (i, from_place);
    let start = match r.below(6) {
        0 if !mine.is_empty() => {
            let (at, q) = mine[pick(r, mine.len())];
            (i, from_place) = (at, None);
            Start::Version(v(q))
        }
        1 if lens.1.is_empty() && !touched.is_empty() => {
            let n = pick(r, touched.len() + 2) + 1;
            (i, from_place) = (touched.len().checked_sub(n).map_or(0, |k| touched[k]), None);
            Start::Back(num(n))
        }
        2 => {
            let t = pick(r, all.len() + 2);
            (i, from_place) = (t.min(all.len()), None);
            Start::Time(T + num(t))
        }
        3 => {
            (i, from_place) = (0, None);
            Start::Earliest
        }
        4 => {
            let at = pick(r, all.len() + 1);
            (i, from_place) = (at, Some(after[at]));
            Start::Place
        }
        _ => {
            (i, from_place) = (all.len(), None);
            Start::Place
        }
    };
    let cursor: Vec<(u16, Version)> = from_place.map(|q| (a, v(q))).into_iter().collect();
    // An end, and the count of batches before it, the start's at least.
    let j = pick(r, all.len() + 1);
    let place = [(a, v(after[j]))];
    let (end, j) = match r.below(5) {
        0 if !mine.is_empty() => {
            let (at, q) = mine[pick(r, mine.len())];
            (Until::Version(v(q)), at + 1)
        }
        1 => (Until::Time(T + num(j)), j),
        2 => (Until::Place(At::Slots(&place[..])), j),
        3 => (Until::Place(At::Slots(&[][..])), all.len()),
        _ => (Until::Never, i),
    };
    // A version's place is after its commit.
    let least = i + usize::from(matches!(start, Start::Version(_)));
    let (from, to) = (after[i], after[j.max(least)]);
    // The log now and then begins later, its slot cut or only others.
    let first = if r.below(4) == 0 { pick(r, all.len()) } else { 0 };
    let (links, log) = l;
    let cut: Vec<(u16, u64)> = (after[first] > 0).then_some((a, after[first])).into_iter().collect();
    let fx = past_from(links, lens, start, end, At::Slots(&cursor));
    let msgs = serve(links, &fx, &log[first..], &cut, 1 + pick(r, 4))?;
    let (seqs, places, code) = told(&msgs)?;
    let at = format!("{lens:?} from {start:?} {cursor:?} to {end:?}, log from {first}, batches {i} to {j}");
    let value = |upto: u64, among: Option<&[u64]>| {
        let mut rows = Rows::new();
        for x in all.iter().flat_map(|m| &m.mine).filter(|x| x.0 <= upto && among.is_none_or(|s| s.contains(&x.0))) {
            fold(&mut rows, x.1, x.2);
        }
        seen_by(&rows)
    };
    if code == Some(EXPIRED) {
        // Its start, or the lens's last whole value before it, is gone from
        // the log and the ring.
        let kept = (0..first).find(|&k| links.entry(G, num(k) + 1).is_some()).unwrap_or(first);
        let i = after.iter().rposition(|&q| q == from).unwrap();
        let whole = |x: &(u64, &str, Did)| {
            !(grouped && lens.0.len() == 1) && (!grouped || x.1 == "r1") && !matches!(x.2, Did::Field(_))
        };
        let known = kept < i && all[kept..i].iter().flat_map(|m| &m.mine).any(whole);
        return check(!cut.is_empty() && !known, &format!("{at}: expired, with batches from {kept} on"));
    }
    check(code == Some(wire::code::END), &format!("{at}: ended {code:?}"))?;
    let told_at = places.last().copied().unwrap_or(0);
    check(
        from_place.is_some() || places.len() == 1 || told_at == from,
        &format!("{at}: told {places:?}, want {from}"),
    )?;
    let (had, rest): (Vec<u64>, Vec<u64>) = seqs.iter().partition(|&&q| q <= from);
    let (got, want) = (value(from, Some(&had)), value(from, None));
    check(got == want, &format!("{at}: {had:?} fold to {got}, want {want}"))?;
    let named = if let Start::Version(v) = start { v.seq() } else { 0 };
    let reads = |x: &&(u64, &str, Did)| !grouped || lens.0.len() == 1 || x.1 == "r1" || x.0 == named;
    let mut known = Vec::new();
    for m in all.iter().filter(|m| m.mine.iter().any(|x| reads(&x))) {
        known.extend(m.mine.iter().filter(reads).map(|x| x.0));
        known.extend(m.mine.last().map(|x| x.0).filter(|q| known.last() != Some(q)));
    }
    check(had.iter().all(|q| known.contains(q)), &format!("{at}: another row's among {had:?}"))?;
    let want: Vec<u64> = known.into_iter().filter(|&q| q > from && q <= to).collect();
    check(rest == want, &format!("{at}: then {rest:?}, want {want:?}; seen {seen}"))
}
